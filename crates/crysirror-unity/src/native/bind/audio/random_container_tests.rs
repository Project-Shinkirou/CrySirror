// SPDX-License-Identifier: MPL-2.0
use super::*;
use crate::native::{bind, session};
use anyhow::{Context, Result};
use std::{fs, path::PathBuf};

#[test]
#[ignore = "requires Unity 6 Linux Mono managed modules"]
fn original_container_level_follows_pcm_and_transport() -> Result<()> {
    let dir = PathBuf::from(std::env::var("UNITY_FRAMEWORK_DIR")?);
    let version = std::env::var("UNITY_FRAMEWORK_VERSION")?;
    let mut vm = Runtime::with_game_config(Default::default());
    for name in [
        "Unity.Scripting.dll",
        "UnityEngine.ManagedKernelModule.dll",
        "UnityEngine.ScriptingModule.dll",
        "UnityEngine.CoreModule.dll",
    ] {
        let path = dir.join(name);
        if path.is_file() {
            vm.load_assembly(&fs::read(path)?)?;
        }
    }
    let asm = vm.load_assembly(&fs::read(dir.join("UnityEngine.AudioModule.dll"))?)?;
    let e = session::empty_engine_for_target(&version, [320, 180], Some(24));
    bind::install(&mut vm, &e);
    let scene = e.world()?.new_scene("Meter", "meter.unity", 0);
    e.world()?.active_scene = scene;
    let go = bind::core::create_game_object(&e, &mut vm, None, "source", false)?;
    let component = vm.find_type(asm, AS)?;
    let id = bind::core::add_component(&e, &mut vm, go, &component)?;
    let source = e.world()?.wrapper(id)?;
    let meter = vm.find_method(asm, AS, "GetAudioRandomContainerRuntimeMeterValue", 0)?;
    let read = |vm: &mut Runtime| -> Result<f32> {
        Ok(vm
            .invoke(meter.clone(), &[source.clone()])?
            .context("meter")?
            .as_f32()?)
    };
    assert_eq!(read(&mut vm)?, -80.);
    let clip = vm.find_type(asm, "UnityEngine.AudioClip")?;
    let int = vm.builtin("System.Int32");
    let string = vm.builtin("System.String");
    let boolean = vm.builtin("System.Boolean");
    let create = vm.find_method_by_signature(
        &clip,
        "Create",
        &[string, int.clone(), int.clone(), int, boolean],
    )?;
    let name = Value::Object(vm.string("meter")?);
    let clip = vm
        .invoke(
            create,
            &[
                name,
                Value::I32(4096),
                Value::I32(2),
                Value::I32(48000),
                Value::I32(0),
            ],
        )?
        .context("clip")?;
    let cid = e.world()?.id(&clip)?;
    let elem = vm.find_type(asm, ELEM)?;
    let element = Value::Object(vm.new_object(&elem)?);
    let arc = vm.find_type(asm, ARC)?;
    let container = Value::Object(vm.new_object(&arc)?);
    macro_rules! method {
        ($owner:expr,$name:expr,$obj:expr $(,$arg:expr)*)=>{{
            let args=[$obj.clone()$(,$arg.clone())*];
            let m=vm.find_method(asm,$owner,$name,args.len()-1)?;
            vm.invoke(m,&args).context($name)?
        }}
    }
    method!(ELEM, ".ctor", element);
    method!(ELEM, "set_audioClip", element, clip);
    method!(ARC, ".ctor", container);
    let list = Value::Object(vm.new_array(elem, vec![element])?);
    method!(ARC, "set_elements", container, list);
    method!(AS, "set_resource", source, container);
    assert_eq!(method!(AS, "get_resource", source), Some(container));
    method!(AS, "Play", source);
    e.clock.lock().unwrap().realtime += 0.03125;
    assert_eq!(
        method!(AS, "get_isContainerPlaying", source),
        Some(Value::I32(1))
    );
    assert_eq!(read(&mut vm)?, -80.);
    super::super::set_runtime_stereo(&e, cid, 48000, vec![[0., -0.25]; 4096])?;
    let level = read(&mut vm)?;
    assert!(
        (level + 12.0412).abs() < 0.001,
        "level = {level}, voice {:?}, fields {:?}, clip {cid}",
        e.audio()?.voices.get(&id),
        props::component_fields(&e, id)?.0
    );
    method!(AS, "set_mute", source, Value::I32(1));
    assert_eq!(read(&mut vm)?, -80.);
    method!(AS, "set_mute", source, Value::I32(0));
    method!(AS, "Pause", source);
    assert_eq!(read(&mut vm)?, -80.);
    method!(AS, "UnPause", source);
    let level = read(&mut vm)?;
    assert!(
        (level + 12.0412).abs() < 0.001,
        "level = {level}, voice {:?}, fields {:?}, clip {cid}",
        e.audio()?.voices.get(&id),
        props::component_fields(&e, id)?.0
    );
    e.clock.lock().unwrap().realtime += 1.;
    assert_eq!(read(&mut vm)?, -80.);
    assert_eq!(
        method!(AS, "get_isContainerPlaying", source),
        Some(Value::I32(0))
    );
    Ok(())
}
