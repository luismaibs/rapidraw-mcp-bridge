// The bytes that cross the IPC boundary: `[u32 LE length of the JSON][JSON][blob 0][blob 1]...`. The JSON names the
// length of every blob in `_blobs`, so pixels travel as bytes and not as JSON arrays of numbers.

use serde::Serialize;
use serde::de::DeserializeOwned;

pub struct Packet<'a> {
    pub json: &'a [u8],
    pub blobs: Vec<&'a [u8]>,
}

#[derive(serde::Deserialize)]
struct BlobLengths {
    #[serde(default, rename = "_blobs")]
    blobs: Vec<usize>,
}

pub fn decode(body: &[u8]) -> Result<Packet<'_>, String> {
    if body.len() < 4 {
        return Err("mcp_calc: the request is too short".into());
    }
    let n = u32::from_le_bytes([body[0], body[1], body[2], body[3]]) as usize;
    let json = body.get(4..4 + n).ok_or("mcp_calc: the request's JSON is cut short")?;
    let lengths: BlobLengths = serde_json::from_slice(json).map_err(|e| format!("mcp_calc: bad arguments: {e}"))?;
    let mut at = 4 + n;
    let mut blobs = Vec::with_capacity(lengths.blobs.len());
    for len in lengths.blobs {
        let blob = body.get(at..at + len).ok_or("mcp_calc: a blob is cut short")?;
        blobs.push(blob);
        at += len;
    }
    Ok(Packet { json, blobs })
}

impl Packet<'_> {
    pub fn args<T: DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_slice(self.json).map_err(|e| format!("mcp_calc: bad arguments: {e}"))
    }

    pub fn blob(&self, n: usize, what: &str) -> Result<&[u8], String> {
        self.blobs.get(n).copied().ok_or_else(|| format!("mcp_calc: {what} is missing"))
    }

    pub fn optional_blob(&self, n: usize) -> Option<&[u8]> {
        self.blobs.get(n).copied().filter(|b| !b.is_empty())
    }
}

/// A reply: the value as JSON, with the lengths of the blobs that follow it.
pub fn encode<T: Serialize>(value: &T, blobs: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    #[derive(Serialize)]
    struct Reply<'a, T: Serialize> {
        value: &'a T,
        #[serde(rename = "_blobs")]
        blobs: Vec<usize>,
    }
    let json = serde_json::to_vec(&Reply { value, blobs: blobs.iter().map(Vec::len).collect() }).map_err(|e| e.to_string())?;
    let total = 4 + json.len() + blobs.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(&json);
    for blob in blobs {
        out.extend_from_slice(blob);
    }
    Ok(out)
}

/// Weights travel as little-endian f32.
pub fn f32s(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

pub fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let reply = encode(&serde_json::json!({"a": 1}), &[vec![1, 2, 3], vec![]]).unwrap();
        let n = u32::from_le_bytes([reply[0], reply[1], reply[2], reply[3]]) as usize;
        let text = std::str::from_utf8(&reply[4..4 + n]).unwrap();
        assert_eq!(text, r#"{"value":{"a":1},"_blobs":[3,0]}"#);
        let packet = decode(&reply).unwrap();
        assert_eq!(packet.blobs, vec![&[1u8, 2, 3][..], &[][..]]);
        assert_eq!(f32s(&f32_bytes(&[0.5, -1.25])), vec![0.5, -1.25]);
    }
}
