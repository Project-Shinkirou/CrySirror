// SPDX-License-Identifier: MPL-2.0
use crysirror_runtime::Runtime;
use crysirror_wgpu::{Gpu, Renderer, realtime::RealtimeReadback};
use std::{sync::Arc, time::{Duration, Instant}};

#[test]
#[ignore = "requires an actual wgpu adapter; execute explicitly"]
fn real_pixels_keep_submission_order_through_backpressure_and_resize() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("assets")).unwrap();
    std::fs::write(root.join("project.json"), br#"{
        "schema":2,"name":"readback","content_revision":"1","canvas":[3,2],"assets":"assets",
        "clients":[{"name":"game","adapter":"crysirror-script-v1","game":"readback"}]
    }"#).unwrap();
    let mut rt = Runtime::load(&root.join("project.json"), &root.join("state")).unwrap();
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let gpu = Arc::new(pollster::block_on(Gpu::request(&instance, None)).unwrap());
    let mut renderer = Renderer::new(gpu, wgpu::TextureFormat::Bgra8UnormSrgb);
    let mut output = RealtimeReadback::default();
    let raster = [3, 2]; // Both rows need padding; BGRA must be returned as RGBA.
    let resized = [6, 4];
    let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    let logicals = [[3, 2], [6, 4], [9, 6]];
    for (logical, color) in logicals.into_iter().zip(colors) {
        output.try_reserve(&renderer, raster).unwrap().unwrap()
            .render(&mut renderer, &rt.host.scene, &mut rt.assets, logical, color).unwrap();
    }
    assert!(output.try_reserve(&renderer, raster).unwrap().is_none());
    assert!(output.try_reserve(&renderer, resized).unwrap().is_none());
    for (logical, color) in logicals.into_iter().zip(colors) {
        let deadline = Instant::now() + Duration::from_secs(5);
        let frame = loop {
            if let Some(frame) = output.poll(&renderer).unwrap() {
                break frame;
            }
            assert!(Instant::now() < deadline, "realtime readback never became ready");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(frame.logical, logical);
        assert_eq!(frame.raster, raster);
        assert_eq!(frame.pixels, color.repeat(6));
    }
    assert!(!output.has_pending());
    output.try_reserve(&renderer, resized).unwrap().unwrap()
        .render(&mut renderer, &rt.host.scene, &mut rt.assets, logicals[0], colors[0]).unwrap();
    output.quiesce(&renderer).unwrap();
    assert!(output.poll(&renderer).unwrap().is_none());
    assert!(output.try_reserve(&renderer, raster).unwrap().is_some());
}
