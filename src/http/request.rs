use std::collections::HashMap;

#[derive(Debug)]
pub struct Request {
    pub method: String,
    pub path: String,                // path without query (decoded as-is from request line)
    pub query: String,               // raw query string (without '?')
    pub version: String,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,               // RAW BYTES (no lossy UTF-8 conversion)
}

impl Request {
    pub fn parse(raw: &str) -> Option<Request> {
        // Accept both CRLFCRLF and LFLF as header terminator
        let (head, body_raw) = raw
            .split_once("\r\n\r\n")
            .or_else(|| raw.split_once("\n\n"))?;

        let mut lines = head
            .split(|c| c == '\n' || c == '\r')
            .filter(|l| !l.is_empty());

        // request line
        let request_line = lines.next()?;
        let mut rl = request_line.split_whitespace();
        let method = rl.next()?.to_string();
        let target = rl.next()?.to_string();
        let version = rl.next()?.to_string();

        // Split path + query (do NOT percent-decode here)
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p.to_string(), q.to_string()),
            None => (target, String::new()),
        };

        // headers
        let mut headers = HashMap::new();
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_string(), v.trim().to_string());
            }
        }

        // decode chunked if needed (keep bytes raw)
        let mut body_bytes: Vec<u8> = body_raw.as_bytes().to_vec();
        if let Some(te) = headers.get("Transfer-Encoding") {
            if te.eq_ignore_ascii_case("chunked") {
                if let Some(decoded) = decode_chunked(body_raw.as_bytes()) {
                    body_bytes = decoded;
                } else {
                    return None; // incomplete/invalid
                }
            }
        }

        Some(Request {
            method,
            path,
            query,
            version,
            headers,
            body: body_bytes,
        })
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Convenience: path plus query (if present), e.g. "/upload?filename=a.bin"
    pub fn path_with_query(&self) -> String {
        if self.query.is_empty() {
            self.path.clone()
        } else {
            format!("{}?{}", self.path, self.query)
        }
    }
}

/// Minimal chunked-decoder (no trailers support beyond ignoring them)
fn decode_chunked(mut input: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        // read size line (hex up to CR/LF)
        let p = memchr::memchr(b'\n', input)?; // find '\n'
        let mut line = &input[..p]; // may end with '\r'
        if line.ends_with(b"\r") {
            line = &line[..line.len() - 1];
        }
        let size_str = std::str::from_utf8(line).ok()?.trim();
        let size = usize::from_str_radix(size_str, 16).ok()?;
        input = &input[p + 1..];
        if size == 0 {
            // optional trailer headers until CRLF
            if input.starts_with(b"\r\n") || input.starts_with(b"\n") {
                return Some(out);
            }
            if let Some(end) = input.windows(4).position(|w| w == b"\r\n\r\n") {
                let _trailers = &input[..end + 4];
                return Some(out);
            } else {
                return None;
            }
        }
        if input.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&input[..size]);
        // skip data + CRLF
        input = &input[size + 2..];
    }
}
