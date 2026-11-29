use printcaddy_core::{import_capture, trace_outline, Document, TraceOptions};

#[test]
fn a_tinkercad_capture_becomes_a_solid_and_a_hole() {
    let json = r#"{
      "format": "tinkercad-evaluated-world-v1",
      "shapes": [
        {"versions_id": "a", "tags": {"label": "Block", "volumePolarity": 1}},
        {"versions_id": "b", "tags": {"label": "Pocket", "volumePolarity": -1}}
      ],
      "meshes": {
        "a": {"space": "world", "positions": [0,0,0, 10,0,0, 0,0,10]},
        "b": {"space": "world", "positions": [1,1,0, 4,1,0, 1,1,4]}
      }
    }"#;
    let mut doc = Document::new();
    assert_eq!(import_capture(&mut doc, json.as_bytes()).unwrap(), 2);
    let solid = doc.objects().iter().find(|object| object.name == "Block").unwrap();
    let hole = doc.objects().iter().find(|object| object.name == "Pocket").unwrap();
    assert!(!solid.hole);
    assert!(hole.hole);
    assert_eq!(solid.color, printcaddy_core::DEFAULT_MODEL_COLOR);
}

#[test]
fn a_dark_block_traces_to_one_outline() {
    let mut gray = vec![255u8; 8 * 8];
    for y in 2..6 {
        for x in 2..6 {
            gray[y * 8 + x] = 0;
        }
    }
    let svg = trace_outline(8, 8, &gray, TraceOptions { specks: 3, ..TraceOptions::default() });
    assert!(svg.contains("<path"), "{svg}");
    assert!(svg.contains("#8A98A6"));
    assert!(svg.contains("viewBox"));
}
