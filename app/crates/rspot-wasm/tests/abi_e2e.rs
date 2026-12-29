// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! End-to-end characterization tests for the `rspot-wasm` C ABI length-prefixed transport.
use rspot_wasm as _;

unsafe extern "C" {
    fn rspot_input(length: usize) -> *mut u8;
    fn rspot_run() -> *const u8;
    fn rspot_output_len() -> usize;
}

fn encode_parts(parts: &[&str]) -> Vec<u8> {
    let mut buf = Vec::new();

    for part in parts {
        let bytes = part.as_bytes();

        buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(bytes);
    }

    buf
}

fn call_raw(payload: &[u8]) -> String {
    // SAFETY: `rspot_input` allocates `payload.len()` writable bytes valid until `rspot_run`,
    // and `rspot_run` returns a valid pointer to `rspot_output_len()` UTF-8 bytes.
    unsafe {
        let input_ptr = rspot_input(payload.len());

        std::ptr::copy_nonoverlapping(payload.as_ptr(), input_ptr, payload.len());
        let output_ptr = rspot_run();
        let output_len = rspot_output_len();
        let bytes = std::slice::from_raw_parts(output_ptr, output_len);

        std::str::from_utf8(bytes)
            .expect("ABI response must be valid UTF-8")
            .to_string()
    }
}

#[test]
fn abi_execute_analyze_roundtrips_json_response() {
    // Arrange.
    let def = r#"source txt from "*.txt" { warn A forbid "bad" message "found" }"#;
    let payload = encode_parts(&["analyze", def, "a.txt", "bad"]);

    // Act.
    let response = call_raw(&payload);

    // Assert.
    assert!(response.starts_with(r#"{"ok":true,"result":[{"ruleId":"A""#));
}

#[test]
fn abi_execute_project_roundtrips_virtual_import() {
    // Arrange.
    let entry = r#"import "rules.rspot""#;
    let imported = r#"source txt from "*.txt" { warn A forbid "bad" message "found" }"#;
    let payload = encode_parts(&[
        "project/2/analyze",
        "main.rspot",
        "main.rspot",
        entry,
        "rules.rspot",
        imported,
        "a.txt",
        "bad",
    ]);

    // Act.
    let response = call_raw(&payload);

    // Assert.
    assert!(response.starts_with(r#"{"ok":true,"result":[{"ruleId":"A""#));
}

#[test]
fn abi_rejects_malformed_frames_and_invalid_project_headers() {
    // Arrange.
    let expected =
        r#"{"ok":false,"errors":[{"kind":"request","message":"Invalid length-prefixed UTF-8 request","span":null}]}"#;
    let mut bad_utf8 = Vec::new();

    bad_utf8.extend_from_slice(&1u32.to_le_bytes());
    bad_utf8.push(0xFF);

    let frames = vec![
        vec![1, 2],
        vec![5, 0, 0, 0, b'a'],
        bad_utf8,
        encode_parts(&["analyze"]),
        encode_parts(&["analyze", "def", "only_path"]),
        encode_parts(&["project/missing_slash", "main.rspot"]),
        encode_parts(&["project/abc/analyze", "main.rspot"]),
        encode_parts(&["project/5/analyze", "main.rspot"]),
    ];

    // Act.
    let responses: Vec<String> = frames.iter().map(|frame| call_raw(frame)).collect();

    // Assert.
    assert!(responses.iter().all(|resp| resp == expected));
}
