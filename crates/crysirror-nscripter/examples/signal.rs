use crysirror_core::{
    service::{InputFrame, buttons},
    state::ClientId,
};
use crysirror_runtime::{AdapterRegistry, Runtime};
use std::{path::Path, time::Duration};
fn main() -> anyhow::Result<()> {
    let root = Path::new("../Signal");
    let path = root.join("project.json");
    let project = serde_json::from_slice(&std::fs::read(&path)?)?;
    let mut reg = AdapterRegistry::default();
    crysirror_nscripter::register(&mut reg)?;
    let mut r = Runtime::with_registry(project, &path, Path::new("../native-state"), reg)?;
    for stage in [7, 11, 22] {
        for i in 0..600 {
            r.tick(
                16,
                InputFrame {
                    buttons_pressed: if stage != 7 && i == 0 {
                        buttons::ENTER
                    } else {
                        0
                    },
                    ..Default::default()
                },
            )?;
            let state = r.inspect();
            let vm = &state["sessions"][0]["native"];
            if vm["integers"]["0"] == stage {
                let layers = &state["engine"]["layers"]["clients"]["1"];
                if stage == 11 {
                    let asset = layers["4096"]["paint"]["asset"].as_str().unwrap();
                    let pixels = r.assets.surface(ClientId(1), asset).unwrap();
                    assert_eq!(&pixels.rgba[..4], &[24, 180, 90, 255]);
                }
                println!(
                    "{}",
                    serde_json::json!({"stage":stage,"pc":vm["pc"],"wait":vm["wait"],"layers":layers})
                );
                break;
            }
            assert!(i < 599, "{vm}");
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    Ok(())
}
