//! The templates of the `dart:ffi` style argument marshalling.

pub(super) static MARSHAL_TEMPLATES: &[(&str, &str)] = &[
    (
        "ffi_marshalled_call.jinja",
        include_str!("../templates/ffi_marshalled_call.jinja"),
    ),
    (
        "ffi_wire_struct.jinja",
        include_str!("../templates/ffi_wire_struct.jinja"),
    ),
    ("ffi_wire_enum.jinja", include_str!("../templates/ffi_wire_enum.jinja")),
    (
        "ffi_handle_lookup.jinja",
        include_str!("../templates/ffi_handle_lookup.jinja"),
    ),
    (
        "ffi_wire_duration.jinja",
        include_str!("../templates/ffi_wire_duration.jinja"),
    ),
    (
        "ffi_json_support.jinja",
        include_str!("../templates/ffi_json_support.jinja"),
    ),
    (
        "ffi_handle_support.jinja",
        include_str!("../templates/ffi_handle_support.jinja"),
    ),
    (
        "ffi_handle_free.jinja",
        include_str!("../templates/ffi_handle_free.jinja"),
    ),
    (
        "ffi_read_struct.jinja",
        include_str!("../templates/ffi_read_struct.jinja"),
    ),
    ("ffi_read_enum.jinja", include_str!("../templates/ffi_read_enum.jinja")),
    (
        "ffi_take_handle.jinja",
        include_str!("../templates/ffi_take_handle.jinja"),
    ),
    ("ffi_read_text.jinja", include_str!("../templates/ffi_read_text.jinja")),
    ("ffi_read_json.jinja", include_str!("../templates/ffi_read_json.jinja")),
    (
        "ffi_read_big_int.jinja",
        include_str!("../templates/ffi_read_big_int.jinja"),
    ),
    (
        "ffi_read_duration.jinja",
        include_str!("../templates/ffi_read_duration.jinja"),
    ),
    (
        "ffi_take_bytes.jinja",
        include_str!("../templates/ffi_take_bytes.jinja"),
    ),
];
