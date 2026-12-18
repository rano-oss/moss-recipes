// SPDX-FileCopyrightText: 2026 fprintd (pure-Rust) contributors
//
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Extract / build BMKT userid bytes for Synaptics FP3 `Template::Raw` blobs.
//!
//! Disk prints store a standalone GVariant (`child + NUL + signature`). Synaptics
//! uses `(y@ay)` = `(finger_id, userid_bytes)`; the sensor wants the userid only
//! for verify, and prefixed forms for enroll/delete (see [`super::proto`]).

use std::fs::File;
use std::io::Read;
use std::time::{SystemTime, UNIX_EPOCH};

use fprint_core::{Error, Finger, Result};

use crate::moc::synaptics::proto::{DELETE_USER_PREFIX, ENROLL_USER_PREFIX};

/// Peel FP3 Raw into bare userid bytes for [`super::proto::BmktOp::VerifyUser`].
///
/// Accepts:
/// - bare ASCII userid (already unwrapped, e.g. tests / rebuilt prints)
/// - GVariant `(yay)` / nested `v` around `(yay)`
/// - GVariant `ay` or `s`
pub fn bmkt_verify_payload_from_fp3_raw(raw: &[u8]) -> Result<Vec<u8>> {
    if raw.is_empty() {
        return Err(Error::Protocol(
            "synaptics FP3 Raw template is empty".into(),
        ));
    }
    // Already a bare userid (live smoke rebuilds the Print this way).
    if raw.iter().all(|&b| b.is_ascii_graphic() || b == b'-') && raw.starts_with(b"FP1-") {
        return Ok(raw.to_vec());
    }
    let (child, sig) = unwrap_gvariant_leaf(raw)?;
    match sig {
        b"(yay)" => {
            let (_finger, userid) = decode_yay_tuple(child)?;
            Ok(userid.to_vec())
        }
        b"ay" => Ok(child.to_vec()),
        b"s" => {
            let s = child.strip_suffix(&[0]).ok_or_else(|| {
                Error::Protocol("synaptics FP3 Raw GVariant s not NUL-terminated".into())
            })?;
            Ok(s.to_vec())
        }
        other => Err(Error::Protocol(format!(
            "unsupported synaptics FP3 Raw signature {:?} (leaf child {} bytes)",
            String::from_utf8_lossy(other),
            child.len()
        ))),
    }
}

/// Build the bulk-OUT payload for [`super::proto::BmktOp::EnrollUser`].
///
/// HW-verified: confirmed — [`ENROLL_USER_PREFIX`] + userid in enroll.usbmon.
#[must_use]
pub fn bmkt_enroll_payload(userid: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(ENROLL_USER_PREFIX.len() + userid.len());
    out.extend_from_slice(&ENROLL_USER_PREFIX);
    out.extend_from_slice(userid);
    out
}

/// Build the bulk-OUT payload for [`super::proto::BmktOp::DeleteUser`].
///
/// HW-verified: confirmed — [`DELETE_USER_PREFIX`] + userid in delete.usbmon.
#[must_use]
pub fn bmkt_delete_payload(userid: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(DELETE_USER_PREFIX.len() + userid.len());
    out.extend_from_slice(&DELETE_USER_PREFIX);
    out.extend_from_slice(userid);
    out
}

/// Build the bulk-OUT payload for [`super::proto::BmktOp::SeedUser`] (`0xe1`).
///
/// HW-verified: confirmed — `02 01 <len> <userid>` in list-verify.usbmon.
#[must_use]
pub fn bmkt_seed_user_payload(userid: &[u8]) -> Vec<u8> {
    let len = u8::try_from(userid.len()).unwrap_or(u8::MAX);
    let mut out = Vec::with_capacity(3 + userid.len());
    out.push(0x02);
    out.push(0x01);
    out.push(len);
    out.extend_from_slice(&userid[..usize::from(len)]);
    out
}

/// Build the bulk-OUT payload for [`super::proto::BmktOp::IdentifyStart`] (`0xe3`).
///
/// HW-verified: confirmed — `01 <len> <userid>` in list-verify.usbmon.
#[must_use]
pub fn bmkt_identify_start_payload(userid: &[u8]) -> Vec<u8> {
    let len = u8::try_from(userid.len()).unwrap_or(u8::MAX);
    let mut out = Vec::with_capacity(2 + userid.len());
    out.push(0x01);
    out.push(len);
    out.extend_from_slice(&userid[..usize::from(len)]);
    out
}

/// Encode a MoC handle as FP3-compatible Raw GVariant `(yay)` (finger + userid).
///
/// Nested `v` wrapping is omitted: `fprint_fp3` round-trips bare `(yay)` and the
/// verify path accepts it.
#[must_use]
pub fn fp3_raw_from_finger_userid(finger: Finger, userid: &[u8]) -> Vec<u8> {
    let mut child = Vec::with_capacity(1 + userid.len());
    child.push(finger.as_u8());
    child.extend_from_slice(userid);
    child.push(0);
    child.extend_from_slice(b"(yay)");
    child
}

/// Generate a BMKT userid matching the shim's observed spelling on this unit.
///
/// Format (from enroll/delete/list-verify captures):
/// `FP1-00000000-{finger:X}-{8 uppercase hex}-{username}`
///
/// HW-verified: confirmed shape — e.g. `FP1-00000000-A-3A283237-rano`.
pub fn generate_userid(finger: Finger, username: &str) -> Vec<u8> {
    let mut rand = [0u8; 4];
    if File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut rand))
        .is_err()
    {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u32)
            .unwrap_or(0);
        rand = nanos.to_le_bytes();
    }
    format!(
        "FP1-00000000-{:X}-{:02X}{:02X}{:02X}{:02X}-{username}",
        finger.as_u8(),
        rand[0],
        rand[1],
        rand[2],
        rand[3]
    )
    .into_bytes()
}

/// GVariant `(yay)`: finger byte, then `ay` body (last member → no framing offset).
fn decode_yay_tuple(child: &[u8]) -> Result<(u8, &[u8])> {
    if child.is_empty() {
        return Err(Error::Protocol("synaptics (yay) child empty".into()));
    }
    Ok((child[0], &child[1..]))
}

/// Peel nested GVariant `v` wrappers until the leaf signature is not `v`.
fn unwrap_gvariant_leaf(raw: &[u8]) -> Result<(&[u8], &[u8])> {
    let mut cur = raw;
    for _ in 0..8 {
        let sep = cur.iter().rposition(|&b| b == 0).ok_or_else(|| {
            Error::Protocol("FP3 Raw missing GVariant signature separator".into())
        })?;
        let child = &cur[..sep];
        let sig = &cur[sep + 1..];
        if sig != b"v" {
            return Ok((child, sig));
        }
        if child.is_empty() {
            return Err(Error::Protocol(
                "empty nested GVariant v in synaptics FP3 Raw".into(),
            ));
        }
        cur = child;
    }
    Err(Error::Protocol(
        "too many nested GVariant v wrappers in synaptics FP3 Raw".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_nested_v_around_yay_userid() {
        // (yay): finger=7, userid="FP1-test" — no framing offset (ay is last member).
        let mut yay = vec![7u8];
        yay.extend_from_slice(b"FP1-test");
        let mut inner = yay;
        inner.push(0);
        inner.extend_from_slice(b"(yay)");
        let mut nested = inner;
        nested.push(0);
        nested.extend_from_slice(b"v");

        let payload = bmkt_verify_payload_from_fp3_raw(&nested).unwrap();
        assert_eq!(payload, b"FP1-test");
    }

    #[test]
    fn bare_fp1_userid_passthrough() {
        let id = b"FP1-00000000-7-824ED9D3-rano";
        assert_eq!(bmkt_verify_payload_from_fp3_raw(id).unwrap(), id);
    }

    #[test]
    fn enroll_and_delete_payload_prefixes() {
        let id = b"FP1-00000000-A-3A283237-rano";
        assert_eq!(
            bmkt_enroll_payload(id),
            [0x00, 0x01]
                .into_iter()
                .chain(id.iter().copied())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            bmkt_delete_payload(id),
            std::iter::once(0x01)
                .chain(id.iter().copied())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn seed_and_identify_payloads_match_list_verify_capture() {
        let id = b"FP1-00000000-7-824ED9D3-rano";
        assert_eq!(id.len(), 0x1c);
        assert_eq!(
            bmkt_seed_user_payload(id),
            [0x02, 0x01, 0x1c]
                .into_iter()
                .chain(id.iter().copied())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            bmkt_identify_start_payload(id),
            [0x01, 0x1c]
                .into_iter()
                .chain(id.iter().copied())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn fp3_raw_roundtrips_through_verify_peel() {
        let id = b"FP1-00000000-A-3A283237-rano";
        let raw = fp3_raw_from_finger_userid(Finger::RightLittle, id);
        assert_eq!(bmkt_verify_payload_from_fp3_raw(&raw).unwrap(), id);
    }

    #[test]
    fn generate_userid_embeds_finger_and_user() {
        let id = generate_userid(Finger::RightLittle, "rano");
        let s = String::from_utf8(id).unwrap();
        assert!(s.starts_with("FP1-00000000-A-"), "{s}");
        assert!(s.ends_with("-rano"), "{s}");
        assert_eq!(s.len(), "FP1-00000000-A-AABBCCDD-rano".len());
    }
}
