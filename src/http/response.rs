use std::collections::HashMap;
use chrono::Utc;

#[derive(Debug, Clone)]
pub struct Response {
    pub status_code: u16,
    pub status_text: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,     // binary-safe body
    pub chunked: bool,
}

impl Response {
    /// Construct a response with a UTF-8 text body (convenience).
    pub fn new(status_code: u16, status_text: &str, body_text: &str) -> Self {
        Response {
            status_code,
            status_text: status_text.to_string(),
            headers: HashMap::new(),
            body: body_text.as_bytes().to_vec(),
            chunked: false,
        }
    }

    pub fn set_header(&mut self, k: &str, v: &str) {
        self.headers.insert(k.to_string(), v.to_string());
    }

    /// Replace body with text (UTF-8).
    pub fn set_body_text(&mut self, s: &str) {
        self.body = s.as_bytes().to_vec();
    }

    /// Replace body with binary bytes.
    pub fn set_body_bytes(&mut self, b: Vec<u8>) {
        self.body = b;
    }

    #[allow(dead_code)]
    pub fn enable_chunked(&mut self) {
        self.chunked = true;
        self.headers.insert("Transfer-Encoding".to_string(), "chunked".to_string());
        self.headers.remove("Content-Length");
    }

    /// Serialize to raw bytes (binary-safe).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut res = Vec::with_capacity(128 + self.body.len());

        // Status line
        res.extend_from_slice(format!("HTTP/1.1 {} {}\r\n", self.status_code, self.status_text).as_bytes());

        // Date (always emit unless caller set it)
        if !self.headers.contains_key("Date") {
            let date = Utc::now().to_rfc2822();
            res.extend_from_slice(b"Date: ");
            res.extend_from_slice(date.as_bytes());
            res.extend_from_slice(b"\r\n");
        }

        // Default Content-Type if caller didn't set one
        if !self.headers.contains_key("Content-Type") {
            res.extend_from_slice(b"Content-Type: text/html; charset=utf-8\r\n");
        }

        // Headers
        for (k, v) in &self.headers {
            res.extend_from_slice(k.as_bytes());
            res.extend_from_slice(b": ");
            res.extend_from_slice(v.as_bytes());
            res.extend_from_slice(b"\r\n");
        }

        // Content-Length unless chunked
        if !self.chunked {
            res.extend_from_slice(format!("Content-Length: {}\r\n", self.body.len()).as_bytes());
        }

        // Keep-Alive default (your server may override with "close")
        res.extend_from_slice(b"Connection: keep-alive\r\n");
        res.extend_from_slice(b"\r\n");

        if self.chunked {
            // Chunked transfer
            let mut i = 0;
            while i < self.body.len() {
                let end = (i + 8192).min(self.body.len());
                let chunk = &self.body[i..end];
                res.extend_from_slice(format!("{:X}\r\n", chunk.len()).as_bytes());
                res.extend_from_slice(chunk);
                res.extend_from_slice(b"\r\n");
                i = end;
            }
            res.extend_from_slice(b"0\r\n\r\n");
        } else {
            res.extend_from_slice(&self.body);
        }

        res
    }
}
