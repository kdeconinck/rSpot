// =====================================================================================================================
// == LICENSE:                 Copyright (c) 2026 Kevin De Coninck.
// == SPDX-License-Identifier: LicenseRef-PolyForm-Noncommercial-1.0.0
// =====================================================================================================================
//! Length-prefixed UTF-8 transport with instance-owned input and output buffers.
use std::cell::RefCell;

use crate::{DefinitionProject, execute, execute_project, json, report};

#[derive(Default)]
struct Buffers {
    input: Vec<u8>,
    output: String,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers::default());
}

/// Allocates the request buffer; the host must fill it before calling `rspot_run`.
/// The returned pointer is valid until the next call to `rspot_input` or `rspot_run`.
#[unsafe(no_mangle)]
pub extern "C" fn rspot_input(length: usize) -> *mut u8 {
    BUFFERS.with_borrow_mut(|buffers| {
        buffers.input = vec![0; length];

        buffers.input.as_mut_ptr()
    })
}

/// Executes the buffered request and returns its UTF-8 JSON response pointer.
/// The response remains valid until the next call to `rspot_run`.
#[unsafe(no_mangle)]
pub extern "C" fn rspot_run() -> *const u8 {
    BUFFERS.with_borrow_mut(|buffers| {
        buffers.output = request(&buffers.input);
        buffers.input = Vec::new();

        buffers.output.as_ptr()
    })
}

/// Returns the current response length in bytes.
#[unsafe(no_mangle)]
pub extern "C" fn rspot_output_len() -> usize {
    BUFFERS.with_borrow(|buffers| buffers.output.len())
}

fn request(input: &[u8]) -> String {
    let Some(parts) = decode(input) else {
        return invalid_request();
    };

    if parts.len() < 2 || parts.len() % 2 != 0 {
        return invalid_request();
    }

    let files: Vec<_> = parts[2..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| (pair[0], pair[1]))
        .collect();

    if let Some(project) = parts[0].strip_prefix("project/") {
        let Some((count, operation)) = project.split_once('/') else {
            return invalid_request();
        };

        let Some(count) = count.parse::<usize>().ok().filter(|&count| count <= files.len()) else {
            return invalid_request();
        };

        let project = DefinitionProject {
            entry: parts[1],
            files: &files[..count],
        };

        execute_project(operation, &project, &files[count..])
    } else {
        execute(parts[0], parts[1], &files)
    }
}

fn decode(mut input: &[u8]) -> Option<Vec<&str>> {
    let mut parts = Vec::new();

    while !input.is_empty() {
        let length = u32::from_le_bytes(input.get(..4)?.try_into().ok()?) as usize;

        input = &input[4..];
        let text = std::str::from_utf8(input.get(..length)?).ok()?;

        parts.push(text);
        input = &input[length..];
    }

    Some(parts)
}

fn invalid_request() -> String {
    json::object([
        ("ok", "false".into()),
        (
            "errors",
            json::array([report::error("request", "Invalid length-prefixed UTF-8 request", None)]),
        ),
    ])
}
