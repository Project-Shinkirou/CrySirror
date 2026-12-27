// SPDX-License-Identifier: MPL-2.0
use super::{CLASS_SKINNED_MESH_RENDERER, Runtime, Shared, Value, props};
use crate::native::{
    bind::props::mono6,
    render::static_world::skinned_buffers::{TARGET, acquire},
};
use crysirror_dotnet::clr::{metadata::TypeSig, runtime::MethodKey};

const OWNER: &str = "UnityEngine.SkinnedMeshRenderer";

pub(crate) fn install(vm: &mut Runtime, e: &Shared) {
    let Some((asm, verified)) = vm
        .assemblies()
        .find(|(_, a)| a.name == "UnityEngine.CoreModule")
        .map(|(asm, a)| (asm, mono6::verified_linux_core(e, a.module_version_id)))
    else {
        return;
    };
    let Ok(ty) = vm.find_type(asm, OWNER) else {
        return;
    };
    if !verified {
        // Older Mono and IL2CPP return a managed wrapper directly.
        let Ok(buffer) = vm.find_type(asm, "UnityEngine.GraphicsBuffer") else {
            return;
        };
        let mut found = false;
        for (name, previous) in [
            ("GetVertexBufferImpl", false),
            ("GetPreviousVertexBufferImpl", true),
        ] {
            if !vm
                .find_method(asm, OWNER, name, 0)
                .and_then(|m| vm.assembly(asm)?.method(m.token))
                .is_ok_and(|d| {
                    d.owner == ty.token
                        && d.body.is_none()
                        && d.impl_flags == 0x1000
                        && d.signature.has_this
                        && d.signature.generic_arity == 0
                        && d.signature.return_type == TypeSig::Class(buffer.token)
                })
            {
                continue;
            }
            found = true;
            let buffer = buffer.clone();
            super::on(vm, e, OWNER, &[name], 0, false, move |engine, vm, args| {
                let id = engine.world()?.id(&args[0])?;
                let obj = vm.new_object(&buffer)?;
                let _root = vm.root(obj)?;
                let p = acquire(engine, vm, id, previous)?;
                if p == 0 {
                    return Ok(Some(Value::Null));
                }
                vm.set_field(obj, "m_Ptr", Value::NativeInt(p))?;
                Ok(Some(Value::Object(obj)))
            });
        }
        if !found {
            return;
        }
        if let Ok(mut gfx) = e.gfx() {
            gfx.track_skin_buffers = true;
        }
    }
    props::table(
        vm,
        e,
        OWNER,
        &[
            (
                "skinnedMotionVectors",
                "m_SkinnedMotionVectors",
                props::P::Bool(true),
            ),
            ("vertexBufferTarget", TARGET, props::P::Int(1)),
        ],
    );
    if !verified {
        return;
    }
    properties(vm, e, asm);
    for (name, previous) in [
        ("GetVertexBufferImpl_Injected", false),
        ("GetPreviousVertexBufferImpl_Injected", true),
    ] {
        if !vm
            .find_method(asm, OWNER, name, 1)
            .and_then(|m| vm.assembly(asm)?.method(m.token))
            .is_ok_and(|d| {
                d.owner == ty.token && mono6::matches_call(d, &[TypeSig::I], &TypeSig::I)
            })
        {
            continue;
        }
        if let Ok(mut gfx) = e.gfx() {
            gfx.track_skin_buffers = true;
        }
        let (engine, ty) = (e.clone(), ty.clone());
        vm.bind(
            MethodKey::new(OWNER, name, &["System.IntPtr"], true),
            move |vm, args| {
                let r = mono6::component_receiver(
                    &engine,
                    vm,
                    &ty,
                    CLASS_SKINNED_MESH_RENDERER,
                    &args[0],
                )?;
                let id = engine.world()?.id(&r)?;
                Ok(Some(Value::NativeInt(acquire(&engine, vm, id, previous)?)))
            },
        );
    }
}

fn properties(vm: &mut Runtime, e: &Shared, asm: usize) {
    let (Ok(renderer), Ok(mesh), Ok(target)) = (
        vm.find_type(asm, OWNER),
        vm.find_type(asm, "UnityEngine.Mesh"),
        vm.find_type(asm, "UnityEngine.GraphicsBuffer+Target"),
    ) else {
        return;
    };
    for (property, sig, name, field) in [
        ("sharedMesh", TypeSig::I, "System.IntPtr", "m_Mesh"),
        (
            "skinnedMotionVectors",
            TypeSig::Bool,
            "System.Boolean",
            "m_SkinnedMotionVectors",
        ),
        (
            "vertexBufferTarget",
            TypeSig::ValueType(target.token),
            "UnityEngine.GraphicsBuffer+Target",
            TARGET,
        ),
    ] {
        for set in [false, true] {
            let call = format!("{}_{}_Injected", if set { "set" } else { "get" }, property);
            let (params, names, result) = if set {
                (
                    vec![TypeSig::I, sig.clone()],
                    vec!["System.IntPtr", name],
                    TypeSig::Void,
                )
            } else {
                (vec![TypeSig::I], vec!["System.IntPtr"], sig.clone())
            };
            if !vm
                .find_method(asm, OWNER, &call, params.len())
                .and_then(|m| vm.assembly(asm)?.method(m.token))
                .is_ok_and(|d| {
                    d.owner == renderer.token && mono6::matches_call(d, &params, &result)
                })
            {
                continue;
            }
            let (e, renderer, mesh) = (e.clone(), renderer.clone(), mesh.clone());
            vm.bind(
                MethodKey::new(OWNER, &call, &names, true),
                move |vm, args| {
                    let obj = mono6::component_receiver(
                        &e,
                        vm,
                        &renderer,
                        CLASS_SKINNED_MESH_RENDERER,
                        &args[0],
                    )?;
                    let id = e.world()?.id(&obj)?;
                    if !set {
                        if field == "m_Mesh" {
                            let h = match props::object_id(&e, vm, id, field)? {
                                Some(mid) => e.world()?.marshal_handle(vm, mid)?,
                                None => 0,
                            };
                            return Ok(Some(Value::NativeInt(h)));
                        }
                        return Ok(Some(Value::I32(props::get_num(&e, id, field, 1.)? as i32)));
                    }
                    if field == "m_Mesh" {
                        let value = match args[1] {
                            Value::NativeInt(0) => Value::Null,
                            _ => mono6::asset_receiver(&e, vm, &mesh, super::CLASS_MESH, &args[1])?,
                        };
                        if props::object_id(&e, vm, id, field)? != e.world()?.try_id(&value) {
                            props::set_object(&e, id, field, &value)?;
                            crate::native::render::static_world::skinned_buffers::invalidate(
                                &e, vm, id,
                            )?;
                        }
                    } else {
                        let v = args[1].as_i32()?;
                        let value = if field == TARGET {
                            crate::managed::Value::Int(i64::from(v))
                        } else {
                            crate::managed::Value::Bool(v != 0)
                        };
                        if props::get_num(&e, id, field, 1.)? as i32 != v {
                            props::update_fields(&e, id, |f| props::set_field(f, field, value))?;
                            if field == TARGET {
                                crate::native::render::static_world::skinned_buffers::invalidate(
                                    &e, vm, id,
                                )?;
                            }
                        }
                    }
                    Ok(None)
                },
            );
        }
    }
}
