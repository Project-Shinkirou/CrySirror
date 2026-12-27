// SPDX-License-Identifier: MPL-2.0
//! Direct DOTS instancing commands from the v2 managed culling callback.
//! Resolve field layouts through the loaded player: pointer fields and range
//! filters changed between Unity releases. Indirect and procedural commands
//! require the corresponding GPU execution path.
use super::*;
use crate::native::bind::{camera::View, collections, compute, extras::get_field, jobs, props};
use crysirror_dotnet::clr::{ObjectRef, TypeHandle};

const HEADER: &str = "UnityEngine.Rendering.BatchCullingOutputDrawCommands";
const DRAW: &str = "UnityEngine.Rendering.BatchDrawCommand";
const RANGE: &str = "UnityEngine.Rendering.BatchDrawRange";
const SPLIT: &str = "UnityEngine.Rendering.CullingSplit";
const OUTPUT: &str = "UnityEngine.Rendering.BatchRendererCullingOutput";
const LOD: &str = "UnityEngine.Rendering.LODParameters";

pub(super) fn metadata(vm: &mut Runtime, ptr: usize, count: i32) -> R<Vec<u8>> {
    let bytes = usize::try_from(count)
        .ok()
        .and_then(|n| n.checked_mul(8))
        .ok_or_else(|| host("invalid BRG metadata count"))?;
    if bytes == 0 {
        return Ok(Vec::new());
    }
    if ptr == 0 {
        return Err(host("null BRG metadata"));
    }
    vm.read_native(ptr, bytes)
}

fn number(vm: &Runtime, v: &Value, name: &str) -> R<i32> {
    get_field(vm, v, name)?.as_i32()
}

fn offset(vm: &Runtime, v: &Value, name: &str) -> R<usize> {
    usize::try_from(number(vm, v, name)?).map_err(|_| host(format!("invalid BRG {name}")))
}

fn address(vm: &Runtime, v: &Value, name: &str) -> R<usize> {
    Ok(get_field(vm, v, name)?.as_native_int()? as usize)
}

fn layout(e: &Engine, vm: &mut Runtime, name: &str) -> R<(TypeHandle, usize)> {
    let ty = e.managed_type(vm, name)?;
    let size = vm
        .unmanaged_size(&ty)?
        .filter(|&n| n != 0)
        .ok_or_else(|| host(format!("non-blittable {name}")))?;
    Ok((ty, size))
}

fn at(base: usize, i: usize, stride: usize) -> R<usize> {
    i.checked_mul(stride)
        .and_then(|n| base.checked_add(n))
        .ok_or_else(|| host("BRG array overflow"))
}

fn checked_span(start: usize, n: usize, limit: usize) -> R<std::ops::Range<usize>> {
    let end = start
        .checked_add(n)
        .filter(|&v| v <= limit)
        .ok_or_else(|| host("invalid BRG command span"))?;
    Ok(start..end)
}

fn load_instance(
    vm: &mut Runtime,
    buffer: (usize, usize),
    properties: &[(String, u32)],
    instance: usize,
) -> R<(Mat4, MaterialData)> {
    let (base, len) = buffer;
    let mut matrix = None;
    let mut values = MaterialData::default();
    for (name, meta) in properties {
        let slot = if meta & 0x8000_0000 != 0 { instance } else { 0 };
        let width = match name.as_str() {
            MATRICES | "unity_WorldToObject" => 48,
            "_Color" | "_BaseColor" | "_EmissionColor" | "_SpecColor" | "unity_LODFade"
            | "unity_LightmapST" => 16,
            "_Metallic" | "_Smoothness" | "_Cutoff" | "_BumpScale" => 4,
            other => return Err(host(format!("unsupported BRG metadata property {other}"))),
        };
        let pos = at((meta & 0x7fff_ffff) as usize, slot, width)?;
        checked_span(pos, width, len)?;
        let raw = vm.read_native(at(base, pos, 1)?, width)?;
        let mut f = [0f32; 12];
        for (dst, src) in f.iter_mut().zip(raw.chunks_exact(4)) {
            *dst = f32::from_le_bytes(src.try_into().unwrap());
        }
        match width {
            48 => {
                let m = Mat4::from_cols(
                    Vec3::from_slice(&f).extend(0.),
                    Vec3::from_slice(&f[3..]).extend(0.),
                    Vec3::from_slice(&f[6..]).extend(0.),
                    Vec3::from_slice(&f[9..]).extend(1.),
                );
                if name == MATRICES {
                    matrix = Some(m);
                }
                values.matrices.insert(name.clone(), m);
            }
            16 => {
                values.colors.insert(name.clone(), Vec4::from_slice(&f));
            }
            _ => {
                values.floats.insert(name.clone(), f[0]);
            }
        }
    }
    Ok((
        matrix.ok_or_else(|| host("BRG batch lacks unity_ObjectToWorld"))?,
        values,
    ))
}

fn dispatch(e: &Engine, vm: &mut Runtime, h: isize, header: &Value) -> R<Vec<Instance>> {
    for label in [
        "indirectDrawCommandCount",
        "proceduralDrawCommandCount",
        "proceduralIndirectDrawCommandCount",
    ] {
        if let Ok(n) = number(vm, header, label)
            && n != 0
        {
            return Err(host(format!("BRG {label} requires GPU command execution")));
        }
    }
    let nr = offset(vm, header, "drawRangeCount")?;
    let nd = offset(vm, header, "drawCommandCount")?;
    let nv = offset(vm, header, "visibleInstanceCount")?;
    let ranges = address(vm, header, "drawRanges")?;
    let draws = address(vm, header, "drawCommands")?;
    let ids = address(vm, header, "visibleInstances")?;
    let (range_ty, range_size) = layout(e, vm, RANGE)?;
    let (draw_ty, draw_size) = layout(e, vm, DRAW)?;
    let mut result = Vec::new();
    for r in 0..nr {
        let range = vm.native_typed_read(at(ranges, r, range_size)?, &range_ty)?;
        if let Ok(t) = number(vm, &range, "drawCommandsType")
            && t != 0
        {
            return Err(host("non-direct BRG draw range"));
        }
        let filter = get_field(vm, &range, "filterSettings")?;
        let layer = number(vm, &filter, "layer")?;
        let receive = number(vm, &filter, "m_receiveShadows")? != 0;
        let begin = offset(vm, &range, "drawCommandsBegin")?;
        let count = offset(vm, &range, "drawCommandsCount")?;
        for idx in checked_span(begin, count, nd)? {
            let draw = vm.native_typed_read(at(draws, idx, draw_size)?, &draw_ty)?;
            let batch = decode_u32_id(vm, &get_field(vm, &draw, "batchID")?)?;
            let mat = decode_u32_id(vm, &get_field(vm, &draw, "materialID")?)?;
            let mesh = decode_u32_id(vm, &get_field(vm, &draw, "meshID")?)?;
            let submesh = number(vm, &draw, "submeshIndex")?;
            let start = offset(vm, &draw, "visibleOffset")?;
            let n = offset(vm, &draw, "visibleCount")?;
            let (mesh, material, props, buffer) = {
                let g = e.gfx()?;
                let group = g
                    .brg
                    .live
                    .get(&h)
                    .ok_or_else(|| host("BRG destroyed during culling"))?;
                let mesh = *group
                    .meshes
                    .get(&mesh)
                    .ok_or_else(|| host("unregistered BRG mesh"))?;
                let mat = *group
                    .materials
                    .get(&mat)
                    .ok_or_else(|| host("unregistered BRG material"))?;
                let b = group
                    .v2_batches
                    .get(&batch)
                    .ok_or_else(|| host("unregistered BRG batch"))?;
                let props: Vec<_> = b
                    .metadata
                    .chunks_exact(8)
                    .map(|v| {
                        let id = i32::from_le_bytes(v[..4].try_into().unwrap());
                        (
                            g.property_name(id),
                            u32::from_le_bytes(v[4..].try_into().unwrap()),
                        )
                    })
                    .collect();
                (
                    mesh,
                    mat,
                    props,
                    (b.buffer_handle, b.buffer_offset, b.window_size),
                )
            };
            let buf = compute::batch_range(e, buffer.0, buffer.1, buffer.2)?;
            for i in checked_span(start, n, nv)? {
                let word = vm.read_native(at(ids, i, 4)?, 4)?;
                let slot = u32::from_le_bytes(word.try_into().unwrap()) as usize;
                let (matrix, values) = load_instance(vm, buf, &props, slot)?;
                if matrix.is_finite() && matrix.transform_vector3(Vec3::ONE) != Vec3::ZERO {
                    result.push(Instance {
                        mesh,
                        material,
                        submesh,
                        layer,
                        receive,
                        matrix,
                        values,
                    });
                }
            }
        }
    }
    Ok(result)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect(
    e: &Engine,
    vm: &mut Runtime,
    camera: i32,
    h: isize,
    group: ObjectRef,
    context: isize,
    view: &View,
    planes: &[u8],
) -> R<Vec<Instance>> {
    let (ty, size) = layout(e, vm, HEADER)?;
    let (split_ty, split_size) = layout(e, vm, SPLIT)?;
    let split_offset = (size + 15) & !15;
    let plane_offset = (split_offset + split_size + 15) & !15;
    let base = alloc(vm, plane_offset + planes.len())?;
    let result = (|| {
        vm.write_native(base, &vec![0; plane_offset])?;
        vm.write_native(base + plane_offset, planes)?;
        let inv = view.world_to_camera.inverse();
        let ortho = view.projection.w_axis.w == 1.;
        let (fields, _) = props::component_fields(e, camera)?;
        let mask = fields
            .fields("m_CullingMask")
            .and_then(|m| m.int("m_Bits"))
            .unwrap_or(-1) as i32;
        let matrix = e
            .layouts
            .new_mat4(vm, view.projection * view.world_to_camera)?;
        let local = e.layouts.new_mat4(vm, inv)?;
        let split = named(
            e,
            vm,
            SPLIT,
            &[
                ("cullingPlaneCount", Value::I32(6)),
                ("cullingPlaneOffset", Value::I32(0)),
                (
                    "nearPlane",
                    Value::F32(fields.float("near clip plane").unwrap_or(0.3) as f32),
                ),
                ("cullingMatrix", matrix),
            ],
        )?;
        vm.native_typed_write(base + split_offset, &split_ty, &split)?;
        let out = named(
            e,
            vm,
            OUTPUT,
            &[
                ("localToWorldMatrix", local),
                (
                    "cullingPlanes",
                    Value::NativeInt((base + plane_offset) as isize),
                ),
                ("cullingPlaneCount", Value::I32(6)),
                (
                    "cullingSplits",
                    Value::NativeInt((base + split_offset) as isize),
                ),
                ("cullingSplitCount", Value::I32(1)),
                ("viewType", Value::I32(1)),
                ("projectionType", Value::I32(if ortho { 2 } else { 1 })),
                (
                    "viewID",
                    Value::I64(e.world()?.instance_id(camera)? as u32 as i64),
                ),
                ("sceneCullingMask", Value::I64(-1)),
                ("cullingLayerMask", Value::I32(mask)),
                ("drawCommands", Value::NativeInt(base as isize)),
            ],
        )?;
        let position = e.layouts.new_vec3(vm, inv.w_axis.truncate())?;
        let lod = named(
            e,
            vm,
            LOD,
            &[
                ("m_IsOrthographic", Value::I32(ortho as i32)),
                ("m_CameraPosition", position),
                (
                    "m_FieldOfView",
                    Value::F32(fields.float("field of view").unwrap_or(60.) as f32),
                ),
                (
                    "m_OrthoSize",
                    Value::F32(fields.float("orthographic size").unwrap_or(5.) as f32),
                ),
                ("m_CameraPixelHeight", Value::I32(view.pixel[3] as i32)),
            ],
        )?;
        let output_ty = e.managed_type(vm, OUTPUT)?;
        let lod_ty = e.managed_type(vm, LOD)?;
        let out = vm.box_value(out, &output_ty)?.as_object()?;
        let _out_root = vm.root(out)?;
        let lod = vm.box_value(lod, &lod_ty)?.as_object()?;
        let _lod_root = vm.root(lod)?;
        let call = vm
            .invoke_static(
                output_ty.assembly,
                BRG,
                "InvokeOnPerformCulling",
                &[
                    Value::Object(group),
                    Value::ByRef(ManagedByRef::Boxed(out)),
                    Value::ByRef(ManagedByRef::Boxed(lod)),
                    Value::NativeInt(context),
                ],
            )
            .and_then(|_| jobs::complete_all(e, vm));
        let header = vm.native_typed_read(base, &ty)?;
        let result = call.and_then(|_| {
            let draws = dispatch(e, vm, h, &header);
            if vm
                .find_method(output_ty.assembly, BRG, "InvokeOnFinishedCulling", 2)
                .is_ok()
            {
                let token = get_field(
                    vm,
                    &Value::ByRef(ManagedByRef::Boxed(out)),
                    "customCullingResult",
                )?;
                vm.invoke_static(
                    output_ty.assembly,
                    BRG,
                    "InvokeOnFinishedCulling",
                    &[Value::Object(group), token],
                )?;
            }
            draws
        });
        let mut released = std::collections::HashSet::new();
        let mut error = None;
        for field in [
            "drawCommands",
            "indirectDrawCommands",
            "proceduralDrawCommands",
            "proceduralIndirectDrawCommands",
            "visibleInstances",
            "drawRanges",
            "instanceSortingPositions",
            "drawCommandPickingInstanceIDs",
            "drawCommandPickingEntityIds",
        ] {
            if let Ok(p) = address(vm, &header, field)
                && p != 0
                && released.insert(p)
                && let Err(err) = collections::release_temp_job(e, vm, p)
            {
                error = Some(err);
            }
        }
        let rows = result?;
        if let Some(err) = error {
            return Err(err);
        }
        Ok(rows)
    })();
    vm.release_domain_storage(base)?;
    result
}

#[test]
#[cfg(test)]
#[ignore = "requires stock Unity 6 Linux Mono modules and BatchRendererLifecycle.dll"]
fn original_direct_culling() -> anyhow::Result<()> {
    use crate::native::{
        bind::{
            self,
            core::{add_component, create_game_object},
        },
        session,
    };
    use anyhow::Context;
    let dir = std::path::PathBuf::from(std::env::var("UNITY_FRAMEWORK_DIR")?);
    let mut vm = Runtime::with_game_config(Default::default());
    for name in ["SharedInternals", "ManagedKernel", "Scripting", "Core"] {
        let f = dir.join(format!("UnityEngine.{name}Module.dll"));
        if f.is_file() {
            vm.load_assembly(&std::fs::read(f)?)?;
        }
    }
    let script = vm.load_assembly(&std::fs::read(std::env::var("UNITY_BRG_HARNESS")?)?)?;
    let e = session::empty_engine_for_target(
        &std::env::var("UNITY_FRAMEWORK_VERSION")?,
        [640, 360],
        Some(24),
    );
    bind::install(&mut vm, &e);
    let scene = e.world()?.new_scene("BRG", "BRG.unity", 0);
    e.world()?.scene_mut(scene).unwrap().loaded = true;
    e.world()?.active_scene = scene;
    let go = create_game_object(&e, &mut vm, None, "Camera", false)?;
    let cam = e.managed_type(&mut vm, "UnityEngine.Camera")?;
    let camera = add_component(&e, &mut vm, go, &cam)?;
    let mut args = Vec::new();
    for (ty, id) in [("BatchID", 5), ("BatchMeshID", 6), ("BatchMaterialID", 7)] {
        args.push(encode_u32_id(
            &e,
            &mut vm,
            &format!("UnityEngine.Rendering.{ty}"),
            id,
        )?);
    }
    let group = vm
        .invoke_static(script, "BatchRendererLifecycle", "Create", &args)?
        .context("group")?;
    let h = handle(&mut vm, &group)?;
    let handle = compute::new_buffer(&e, &mut vm, 80, 4, 32)?;
    let (base, _) = compute::batch_range(&e, handle as u32, 16, 256)?;
    for i in 0..3 {
        let m = [1f32, 0., 0., 0., 1., 0., 0., 0., 1., i as f32, 3., 4.];
        let color = [0.25f32, i as f32 / 2., 0.5, 1.];
        vm.write_native(
            base + 48 * i,
            &m.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>(),
        )?;
        vm.write_native(
            base + 144 + 16 * i,
            &color
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
        )?;
    }
    {
        let mut gfx = e.gfx()?;
        let mut data = Vec::new();
        for (key, addr) in [(MATRICES, 0x80000000u32), ("_BaseColor", 0x80000090)] {
            data.extend(gfx.property_id(key).to_le_bytes());
            data.extend(addr.to_le_bytes());
        }
        let g = gfx.brg.live.get_mut(&h).context("live group")?;
        g.meshes.insert(6, 22);
        g.materials.insert(7, 33);
        g.v2_batches.insert(
            5,
            V2Batch {
                buffer_handle: handle as u32,
                buffer_offset: 16,
                window_size: 256,
                metadata: data,
            },
        );
    }
    let active = || e.collection_memory.lock().unwrap().temp_jobs();
    let prior = active();
    for i in 1..=2 {
        let rows = visible(&e, &mut vm, camera)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(active(), prior);
        collections::expire_temp(&e, &mut vm)?;
        assert_eq!(
            vm.invoke_static(script, "BatchRendererLifecycle", "Finished", &[])?
                .context("finished count")?
                .as_i32()?,
            i
        );
        for (row, x) in rows.iter().zip([2., 0.]) {
            assert_eq!(
                (row.mesh, row.submesh, row.material, row.layer, row.receive),
                (22, 2, 33, 3, true)
            );
            assert_eq!(row.matrix, Mat4::from_translation(Vec3::new(x, 3., 4.)));
            assert_eq!(
                row.values.colors["_BaseColor"],
                Vec4::new(0.25, x / 2., 0.5, 1.)
            );
        }
    }
    e.gfx()?
        .brg
        .live
        .get_mut(&h)
        .unwrap()
        .v2_batches
        .get_mut(&5)
        .unwrap()
        .window_size = 64;
    assert!(
        visible(&e, &mut vm, camera)
            .err()
            .context("expected window overflow")?
            .to_string()
            .contains("command span")
    );
    assert_eq!(active(), prior);
    e.gfx()?.brg.live.get_mut(&h).unwrap().enabled_view_types = vec![2];
    assert!(visible(&e, &mut vm, camera)?.is_empty());
    Ok(())
}
