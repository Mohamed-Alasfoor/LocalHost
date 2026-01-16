# 🖥️ Localhost Web Server

A lightweight HTTP/1.1 web server implemented in **Rust**, supporting **Epoll**, **CGI execution**, and **multi-virtual hosting**.  
Developed for educational and performance auditing purposes — fully functional, standards-compliant, and tested under load.

---

## 🚀 Features

- **HTTP/1.1 compliant** (persistent & non-persistent connections)
- **Epoll-based event loop** for high concurrency
- **Static file serving** (HTML, CSS, JS, images)
- **CGI support** (`.py`, `.sh`, etc.)
- **Chunked & unchunked POST handling**
- **Virtual Hosts (vhosts)** via configuration file
- **Error pages (404, 405, 500, etc.)**
- **Session cookies** management (`Set-Cookie: SID=...`)
- **Configurable ports, roots, and route handling**
- **Robust timeout and signal handling**
- **Stress-tested** using `siege` with 99.5%+ availability

---

## ⚙️ Configuration

Configuration file example (`localhost.conf`):

```ini
[server "demo"]
host = 127.0.0.1
port = 8080
root = ./sites/demo
index = index.html

[server "broken"]
host = 127.0.0.1
port = 8080
root = ./sites/broken
index = index.html
```

> - Multiple servers (vhosts) supported.  
> - The server will reject duplicate port bindings or invalid configurations gracefully.

---

## ▶️ Usage

```bash
# Build
cargo build --release

# Run the server
./target/release/localhost server.conf
```

Access via browser or curl:

```bash
curl -i http://127.0.0.1:8080/
```

To test a specific virtual host:

```bash
curl -i --resolve demo.com:8080:127.0.0.1 http://demo.com:8080/
```

---

## 🧩 CGI Testing

### Unchunked POST (HTML form)
```html
<form method="POST" action="/py/echo.py">
  <input type="text" name="name">
  <input type="submit">
</form>
```

### Chunked POST (curl)
```bash
printf 'hello from chunks\n' |   curl -v --http1.1 -X POST --data-binary @- http://127.0.0.1:8080/py/echo.py
```

> ✅ The server correctly handles both `Content-Length` and `Transfer-Encoding: chunked` requests.

---

## 🔧 Audit Summary

| Test | Result |
|------|---------|
| **Static & Dynamic Routes** | ✅ Passed |
| **CGI Execution (Python)** | ✅ Works (chunked & unchunked) |
| **Multiple Ports & Vhosts** | ✅ Working as expected |
| **Duplicate Port Handling** | ✅ Error detected correctly |
| **Invalid Config Isolation** | ✅ Working (one broken config doesn’t affect others) |
| **Siege Load Test** | ✅ 99.5%+ availability |
| **Memory Leak Check (`top`)** | ✅ Stable RSS |
| **No Hanging Connections (`ss -tan`)** | ✅ Passed |

---

## 📊 Siege Benchmark

Command:
```bash
siege -b http://127.0.0.1:8080/
```

Results:
```json
{
  "transactions": 3502,
  "availability": 100.00,
  "elapsed_time": 8.78,
  "response_time": 0.06,
  "transaction_rate": 398.86,
  "successful_transactions": 3502,
  "failed_transactions": 0
}
```

---


## 🧾 License

MIT License – for educational use.

---

## 🧪 Notes for Auditors

This project was fully tested using:
- **curl** for manual HTTP tests  
- **siege** for stress & availability benchmarks  
- **top / ps / ss** for memory and socket diagnostics  

All required functionalities are verified and documented in individual `audit.md` reports.
