//! `content-encoding` expectations: no compression layer is wired, so only an expected absence is asserted.

use std::collections::BTreeMap;

use super::http::{HeaderCheck, plan_expected_headers};

#[test]
fn plan_expected_headers_keeps_an_absent_content_encoding() {
    let headers = BTreeMap::from([("Content-Encoding".to_string(), "<<absent>>".to_string())]);
    let planned = plan_expected_headers(&headers, false);
    assert_eq!(planned.len(), 1);
    assert_eq!(planned[0].check, HeaderCheck::Absent);
}
