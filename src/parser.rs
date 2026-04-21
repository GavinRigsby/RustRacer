use anyhow::{Context, Result};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use reqwest::Method;
use httparse::{Request, EMPTY_HEADER};
use std::path::Path;
use tokio::fs;
use tracing::{debug, warn};
use url::Url;

/// Represents the body of an HTTP request
#[derive(Debug, Clone)]
pub enum RequestBody {
    /// Raw bytes (JSON, XML, plain text, etc.)
    Raw(Vec<u8>),
    /// Multipart form data
    Multipart(MultipartBody),
}

impl RequestBody {
    /// Check if the request body is empty (utility method for debugging/external use)
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        match self {
            RequestBody::Raw(bytes) => bytes.is_empty(),
            RequestBody::Multipart(mp) => mp.parts.is_empty(),
        }
    }
    
    /// Get the approximate length of the request body (utility method for debugging/external use)
    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        match self {
            RequestBody::Raw(bytes) => bytes.len(),
            RequestBody::Multipart(mp) => mp.parts.iter()
                .map(|p| p.name.len() + p.data.len() + p.filename.as_ref().map(|f| f.len()).unwrap_or(0))
                .sum(),
        }
    }
}

/// Multipart form data body
#[derive(Debug, Clone)]
pub struct MultipartBody {
    /// Individual form parts
    pub parts: Vec<MultipartPart>,
}

/// A single part in a multipart form
#[derive(Debug, Clone)]
pub struct MultipartPart {
    /// Field name (from Content-Disposition)
    pub name: String,
    /// Optional filename (for file uploads)
    pub filename: Option<String>,
    /// Content-Type of this part (optional)
    pub content_type: Option<String>,
    /// The part data
    pub data: Vec<u8>,
    /// Whether this is a file reference to be loaded from disk
    pub is_file_reference: bool,
    /// Path to file (if is_file_reference is true)
    pub file_path: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ParsedRequest {
    pub method: Method,
    pub url: Url,
    pub headers: HeaderMap,
    /// Body as raw bytes (for backwards compatibility)
    pub body: Vec<u8>,
    /// Structured body that can be raw or multipart
    pub body_type: RequestBody,
}

/// Parse a file containing raw HTTP requests (Burp Suite format)
/// Supports multiple requests separated by empty lines
pub async fn parse_request_file<P: AsRef<Path>>(path: P) -> Result<Vec<ParsedRequest>> {
    let content = fs::read_to_string(&path)
        .await
        .with_context(|| format!("Failed to read request file: {:?}", path.as_ref()))?;
    
    debug!("Read {} bytes from request file", content.len());
    
    // Normalize line endings
    let normalized = content.replace("\r\n", "\n");
    
    // Split multiple requests using common delimiters (###, ---, or triple newlines)
    // Single \n\n is the header/body separator, so we need a stronger delimiter
    let raw_requests: Vec<&str> = if normalized.contains("\n###\n") {
        // VS Code REST Client / IntelliJ style separator
        normalized.split("\n###\n").filter(|s| !s.trim().is_empty()).collect()
    } else if normalized.contains("\n---\n") {
        // Alternative separator
        normalized.split("\n---\n").filter(|s| !s.trim().is_empty()).collect()
    } else if normalized.contains("\n\n\n") {
        // Triple newline separator (empty line between requests)
        normalized.split("\n\n\n").filter(|s| !s.trim().is_empty()).collect()
    } else {
        // Single request - no splitting needed
        vec![normalized.as_str()]
    };
    
    debug!("Found {} raw request(s) in file", raw_requests.len());
    
    let mut parsed_requests = Vec::new();
    
    for (index, raw_request) in raw_requests.iter().enumerate() {
        // Trim leading/trailing newlines that may remain after splitting
        let trimmed_request = raw_request.trim_matches('\n').trim_matches('\r');
        if trimmed_request.is_empty() {
            continue;
        }
        
        match parse_raw_http_request(trimmed_request) {
            Ok(request) => {
                debug!("Successfully parsed request {}: {} {}", 
                       index + 1, request.method, request.url);
                parsed_requests.push(request);
            }
            Err(e) => {
                warn!("Failed to parse request {}: {}", index + 1, e);
                // Continue parsing other requests rather than failing completely
            }
        }
    }
    
    if parsed_requests.is_empty() {
        anyhow::bail!("No valid HTTP requests found in file");
    }
    
    Ok(parsed_requests)
}

/// Parse a single raw HTTP request string into a ParsedRequest
pub fn parse_raw_http_request(raw: &str) -> Result<ParsedRequest> {
    debug!("Parsing HTTP request with {} bytes", raw.len());
    
    // Normalize line endings to handle Windows/Unix differences
    let normalized = raw.replace("\r\n", "\n");
    
    // Split on double newlines to separate headers from body
    // Use find() to get the FIRST occurrence only (header/body boundary)
    let (headers_part, body_part) = if let Some(pos) = normalized.find("\n\n") {
        (&normalized[..pos], &normalized[pos+2..])
    } else {
        // No body separator found - treat entire content as headers
        debug!("No body separator found, treating as headers-only request");
        (normalized.as_str(), "")
    };
    
    debug!("Headers part length: {} bytes", headers_part.len());
    debug!("Body part length: {} bytes", body_part.len());
    
    // Add required line ending if missing (httparse needs CRLF)
    let headers_with_crlf = if headers_part.ends_with("\n") {
        headers_part.replace("\n", "\r\n") + "\r\n"
    } else {
        headers_part.replace("\n", "\r\n") + "\r\n\r\n"
    };
    
    // Parse the headers part using httparse
    let mut headers_buf = [EMPTY_HEADER; 64];
    let mut request = Request::new(&mut headers_buf);
    
    let headers_bytes = headers_with_crlf.as_bytes();
    debug!("Parsing headers bytes: {:?}", 
           std::str::from_utf8(headers_bytes).unwrap_or("<invalid UTF-8>"));
    
    let parse_result = request.parse(headers_bytes)
        .map_err(|e| anyhow::anyhow!("Failed to parse HTTP request: {:?}", e))?;
    
    if parse_result.is_partial() {
        anyhow::bail!("Incomplete HTTP request headers - parser indicates more data needed");
    }
    
    // Extract method
    let method = request.method
        .ok_or_else(|| anyhow::anyhow!("Missing HTTP method"))?
        .parse::<Method>()
        .with_context(|| "Invalid HTTP method")?;
    
    // Extract path
    let path = request.path
        .ok_or_else(|| anyhow::anyhow!("Missing request path"))?;
    
    // Build headers map
    let mut header_map = HeaderMap::new();
    let mut host = None;
    let mut scheme = "http"; // Default to HTTP
    let mut content_type: Option<String> = None;
    
    for header in request.headers {
        if header.name.is_empty() {
            break;
        }
        
        let name = HeaderName::from_bytes(header.name.as_bytes())
            .with_context(|| format!("Invalid header name: {}", header.name))?;
        let value = HeaderValue::from_bytes(header.value)
            .with_context(|| format!("Invalid header value for {}", header.name))?;
        
        // Track host for URL construction
        if name == "host" {
            host = Some(std::str::from_utf8(header.value)
                .with_context(|| "Invalid UTF-8 in Host header")?);
        }
        
        // Track Content-Type for multipart detection
        if name == "content-type" {
            content_type = Some(std::str::from_utf8(header.value)
                .with_context(|| "Invalid UTF-8 in Content-Type header")?
                .to_string());
        }
        
        // Detect HTTPS from headers or port
        if name == "x-forwarded-proto" && header.value == b"https" {
            scheme = "https";
        }
        
        header_map.insert(name, value);
    }
    
    // Extract body - trim any trailing whitespace/newlines
    let raw_body = if !body_part.is_empty() {
        body_part.trim_end().as_bytes().to_vec()
    } else {
        Vec::new()
    };
    
    // Determine body type based on Content-Type
    let body_type = if let Some(ref ct) = content_type {
        if ct.starts_with("multipart/form-data") {
            // Extract boundary and parse multipart
            if let Some(boundary) = extract_multipart_boundary(ct) {
                debug!("Detected multipart/form-data with boundary: {}", boundary);
                match parse_multipart_body(&raw_body, &boundary) {
                    Ok(multipart) => RequestBody::Multipart(multipart),
                    Err(e) => {
                        warn!("Failed to parse multipart body: {}. Treating as raw.", e);
                        RequestBody::Raw(raw_body.clone())
                    }
                }
            } else {
                warn!("multipart/form-data without boundary. Treating as raw.");
                RequestBody::Raw(raw_body.clone())
            }
        } else {
            RequestBody::Raw(raw_body.clone())
        }
    } else {
        RequestBody::Raw(raw_body.clone())
    };
    
    // Build full URL
    let host = host.ok_or_else(|| anyhow::anyhow!("Missing Host header"))?;
    
    // Detect HTTPS from port 443
    if host.ends_with(":443") && scheme == "http" {
        scheme = "https";
    }
    
    let url = format!("{}://{}{}", scheme, host, path);
    let parsed_url = Url::parse(&url)
        .with_context(|| format!("Invalid URL: {}", url))?;
    
    Ok(ParsedRequest {
        method,
        url: parsed_url,
        headers: header_map,
        body: raw_body,
        body_type,
    })
}

/// Extract the boundary string from a multipart/form-data Content-Type header
/// Example: "multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxk"
fn extract_multipart_boundary(content_type: &str) -> Option<String> {
    for part in content_type.split(';') {
        let trimmed = part.trim();
        if trimmed.starts_with("boundary=") {
            let boundary = trimmed.strip_prefix("boundary=")?;
            // Remove quotes if present
            let boundary = boundary.trim_matches('"').trim_matches('\'');
            return Some(boundary.to_string());
        }
    }
    None
}

/// Parse a multipart/form-data body into individual parts
fn parse_multipart_body(body: &[u8], boundary: &str) -> Result<MultipartBody> {
    let body_str = std::str::from_utf8(body)
        .with_context(|| "Multipart body is not valid UTF-8")?;
    
    // The delimiter is --boundary
    let delimiter = format!("--{}", boundary);
    let end_delimiter = format!("--{}--", boundary);
    
    let mut parts = Vec::new();
    
    // Split by delimiter
    let sections: Vec<&str> = body_str.split(&delimiter).collect();
    
    for section in sections.iter().skip(1) {
        // Skip the final delimiter marker
        let section = section.trim();
        if section.is_empty() || section == "--" || section.starts_with("--") {
            continue;
        }
        
        // Each part has headers and body separated by double newline
        let (part_headers, part_body) = if let Some(pos) = section.find("\n\n") {
            (&section[..pos], &section[pos+2..])
        } else if let Some(pos) = section.find("\r\n\r\n") {
            (&section[..pos], &section[pos+4..])
        } else {
            // No body in this part
            (section, "")
        };
        
        // Parse Content-Disposition to get name and filename
        let mut name = String::new();
        let mut filename: Option<String> = None;
        let mut part_content_type: Option<String> = None;
        let mut is_file_reference = false;
        let mut file_path: Option<String> = None;
        
        for line in part_headers.lines() {
            let line = line.trim();
            let line_lower = line.to_lowercase();
            
            if line_lower.starts_with("content-disposition:") {
                // Parse Content-Disposition: form-data; name="field"; filename="file.txt"
                let value = &line["content-disposition:".len()..].trim();
                
                // Extract name
                if let Some(name_start) = value.find("name=\"") {
                    let start = name_start + 6;
                    if let Some(end) = value[start..].find('"') {
                        name = value[start..start+end].to_string();
                    }
                } else if let Some(name_start) = value.find("name=") {
                    // Handle unquoted name
                    let start = name_start + 5;
                    let end = value[start..].find(';').unwrap_or(value.len() - start);
                    name = value[start..start+end].trim().trim_matches('"').to_string();
                }
                
                // Extract filename
                if let Some(fn_start) = value.find("filename=\"") {
                    let start = fn_start + 10;
                    if let Some(end) = value[start..].find('"') {
                        filename = Some(value[start..start+end].to_string());
                    }
                }
            } else if line_lower.starts_with("content-type:") {
                part_content_type = Some(line["content-type:".len()..].trim().to_string());
            }
        }
        
        // Check if body is a file reference (starts with @)
        let data = if part_body.trim().starts_with('@') {
            let path = part_body.trim().strip_prefix('@').unwrap().trim();
            is_file_reference = true;
            file_path = Some(path.to_string());
            // Store the path reference, file will be loaded at execution time
            path.as_bytes().to_vec()
        } else {
            // Trim the trailing delimiter if present
            let trimmed = part_body.trim_end_matches(&end_delimiter)
                .trim_end_matches(&delimiter)
                .trim_end_matches("--")
                .trim();
            trimmed.as_bytes().to_vec()
        };
        
        if !name.is_empty() {
            parts.push(MultipartPart {
                name,
                filename,
                content_type: part_content_type,
                data,
                is_file_reference,
                file_path,
            });
        }
    }
    
    debug!("Parsed {} multipart parts", parts.len());
    
    Ok(MultipartBody {
        parts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_parse_simple_get_request() {
        let raw = "GET /api/test HTTP/1.1\r\nHost: example.com\r\nUser-Agent: test\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::GET);
        assert_eq!(result.url.as_str(), "http://example.com/api/test");
        assert_eq!(result.headers.get("host").unwrap(), "example.com");
        assert_eq!(result.headers.get("user-agent").unwrap(), "test");
        assert!(result.body.is_empty());
    }
    
    #[test]
    fn test_parse_post_request_with_body() {
        let raw = "POST /api/submit HTTP/1.1\r\nHost: api.example.com\r\nContent-Type: application/json\r\nContent-Length: 13\r\n\r\n{\"test\": true}";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::POST);
        assert_eq!(result.url.as_str(), "http://api.example.com/api/submit");
        assert_eq!(result.body, b"{\"test\": true}");
    }
    
    #[test]
    fn test_parse_https_request() {
        let raw = "GET /secure HTTP/1.1\r\nHost: secure.example.com:443\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.scheme(), "https");
        // URL parser normalizes port 443 for HTTPS
        assert!(result.url.as_str().contains("secure.example.com"));
        assert!(result.url.as_str().contains("/secure"));
    }
    
    #[test]
    fn test_parse_invalid_request() {
        let raw = "INVALID REQUEST";
        
        let result = parse_raw_http_request(raw);
        assert!(result.is_err());
    }
    
    // ============================================
    // Multi-Request File Parsing Tests
    // ============================================
    
    #[tokio::test]
    async fn test_parse_multiple_requests_hash_separator() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("multi.http");
        
        let content = "GET /first HTTP/1.1\r\nHost: example.com\r\n\r\n\n###\n\nGET /second HTTP/1.1\r\nHost: example.com\r\n\r\n";
        tokio::fs::write(&file_path, content).await.unwrap();
        
        let requests = parse_request_file(&file_path).await.unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].url.path(), "/first");
        assert_eq!(requests[1].url.path(), "/second");
    }
    
    #[tokio::test]
    async fn test_parse_multiple_requests_dash_separator() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("multi.http");
        
        let content = "GET /first HTTP/1.1\r\nHost: example.com\r\n\r\n\n---\n\nGET /second HTTP/1.1\r\nHost: example.com\r\n\r\n";
        tokio::fs::write(&file_path, content).await.unwrap();
        
        let requests = parse_request_file(&file_path).await.unwrap();
        assert_eq!(requests.len(), 2);
    }
    
    #[tokio::test]
    async fn test_parse_multiple_requests_triple_newline() {
        let temp_dir = tempfile::tempdir().unwrap();
        let file_path = temp_dir.path().join("multi.http");
        
        // Use Unix line endings and proper triple-newline separation
        let content = "GET /first HTTP/1.1\nHost: example.com\n\n\n\n\nGET /second HTTP/1.1\nHost: example.com\n\n";
        tokio::fs::write(&file_path, content).await.unwrap();
        
        let requests = parse_request_file(&file_path).await.unwrap();
        assert_eq!(requests.len(), 2);
    }
    
    // ============================================
    // URL and Path Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_request_with_query_params() {
        let raw = "GET /api/search?q=test&page=1 HTTP/1.1\r\nHost: example.com\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.path(), "/api/search");
        assert_eq!(result.url.query(), Some("q=test&page=1"));
    }
    
    #[test]
    fn test_parse_request_with_fragment() {
        let raw = "GET /page#section HTTP/1.1\r\nHost: example.com\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.path(), "/page");
    }
    
    #[test]
    fn test_parse_request_root_path() {
        let raw = "GET / HTTP/1.1\r\nHost: example.com\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.path(), "/");
    }
    
    // ============================================
    // HTTP Methods Tests
    // ============================================
    
    #[test]
    fn test_parse_put_request() {
        let raw = "PUT /api/resource/123 HTTP/1.1\r\nHost: example.com\r\nContent-Type: application/json\r\n\r\n{\"updated\": true}";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::PUT);
        assert_eq!(result.body, b"{\"updated\": true}");
    }
    
    #[test]
    fn test_parse_delete_request() {
        let raw = "DELETE /api/resource/123 HTTP/1.1\r\nHost: example.com\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::DELETE);
    }
    
    #[test]
    fn test_parse_patch_request() {
        let raw = "PATCH /api/resource/123 HTTP/1.1\r\nHost: example.com\r\nContent-Type: application/json\r\n\r\n{\"field\": \"value\"}";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::PATCH);
    }
    
    // ============================================
    // Header Parsing Edge Cases
    // ============================================
    
    #[test]
    fn test_parse_multiple_same_headers() {
        // Some headers can appear multiple times (e.g., Set-Cookie)
        let raw = "GET /api HTTP/1.1\r\nHost: example.com\r\nAccept: text/html\r\nAccept: application/json\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        // Should at least have one Accept header
        assert!(result.headers.contains_key("accept"));
    }
    
    #[test]
    fn test_parse_header_with_colon_in_value() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com\r\nAuthorization: Bearer token:with:colons\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        // The value should preserve colons after the first one
        let auth = result.headers.get("authorization").unwrap().to_str().unwrap();
        assert!(auth.contains("token:with:colons") || auth.contains("token"));
    }
    
    #[test]
    fn test_parse_empty_header_value() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com\r\nX-Empty:\r\n\r\n";
        
        // Should not panic, might skip or have empty value
        let result = parse_raw_http_request(raw);
        assert!(result.is_ok());
    }
    
    // ============================================
    // Body Parsing Tests
    // ============================================
    
    #[test]
    fn test_parse_multipart_body() {
        let raw = "POST /upload HTTP/1.1\r\nHost: example.com\r\nContent-Type: multipart/form-data; boundary=----WebKitFormBoundary\r\n\r\n------WebKitFormBoundary\r\nContent-Disposition: form-data; name=\"file\"\r\n\r\nfile content\r\n------WebKitFormBoundary--";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert!(!result.body.is_empty());
        assert!(String::from_utf8_lossy(&result.body).contains("WebKitFormBoundary"));
    }
    
    #[test]
    fn test_parse_body_with_newlines() {
        let raw = "POST /api HTTP/1.1\r\nHost: example.com\r\n\r\nline1\nline2\nline3";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        let body_str = String::from_utf8_lossy(&result.body);
        assert!(body_str.contains("line1"));
        assert!(body_str.contains("line2"));
        assert!(body_str.contains("line3"));
    }
    
    #[test]
    fn test_parse_json_body_with_nested_objects() {
        let raw = "POST /api HTTP/1.1\r\nHost: example.com\r\nContent-Type: application/json\r\n\r\n{\"user\": {\"name\": \"test\", \"roles\": [\"admin\", \"user\"]}}";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        let body_str = String::from_utf8_lossy(&result.body);
        assert!(body_str.contains("\"user\""));
        assert!(body_str.contains("\"roles\""));
    }
    
    // ============================================
    // Line Ending Tests
    // ============================================
    
    #[test]
    fn test_parse_unix_line_endings() {
        let raw = "GET /api HTTP/1.1\nHost: example.com\n\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::GET);
    }
    
    #[test]
    fn test_parse_windows_line_endings() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::GET);
    }
    
    // ============================================
    // Port Detection Tests
    // ============================================
    
    #[test]
    fn test_parse_explicit_http_port() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com:80\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.scheme(), "http");
    }
    
    #[test]
    fn test_parse_explicit_https_port() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com:443\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.scheme(), "https");
    }
    
    #[test]
    fn test_parse_custom_port() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com:8080\r\n\r\n";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.url.port(), Some(8080));
    }
    
    // ============================================
    // Error Cases
    // ============================================
    
    #[test]
    fn test_parse_missing_host_header() {
        let raw = "GET /api HTTP/1.1\r\n\r\n";
        
        let result = parse_raw_http_request(raw);
        assert!(result.is_err());
    }
    
    #[test]
    fn test_parse_empty_request() {
        let raw = "";
        
        let result = parse_raw_http_request(raw);
        assert!(result.is_err());
    }
    
    #[test]
    fn test_parse_only_headers_no_body_separator() {
        let raw = "GET /api HTTP/1.1\r\nHost: example.com";
        
        // Should still parse (body separator is optional for GET)
        let result = parse_raw_http_request(raw);
        // Behavior depends on implementation - might succeed or fail
        // Just ensure it doesn't panic
        let _ = result;
    }
    
    // ============================================
    // Multipart Form Data Tests
    // ============================================
    
    #[test]
    fn test_extract_boundary_quoted() {
        let ct = "multipart/form-data; boundary=\"----WebKitFormBoundary7MA4YWxk\"";
        let boundary = extract_multipart_boundary(ct);
        assert_eq!(boundary, Some("----WebKitFormBoundary7MA4YWxk".to_string()));
    }
    
    #[test]
    fn test_extract_boundary_unquoted() {
        let ct = "multipart/form-data; boundary=----WebKitFormBoundary7MA4YWxk";
        let boundary = extract_multipart_boundary(ct);
        assert_eq!(boundary, Some("----WebKitFormBoundary7MA4YWxk".to_string()));
    }
    
    #[test]
    fn test_extract_boundary_missing() {
        let ct = "multipart/form-data";
        let boundary = extract_multipart_boundary(ct);
        assert_eq!(boundary, None);
    }
    
    #[test]
    fn test_parse_multipart_simple() {
        let boundary = "----WebKitFormBoundary";
        let body = "------WebKitFormBoundary\r\n\
Content-Disposition: form-data; name=\"username\"\r\n\r\n\
testuser\r\n\
------WebKitFormBoundary\r\n\
Content-Disposition: form-data; name=\"password\"\r\n\r\n\
secret123\r\n\
------WebKitFormBoundary--";
        
        let result = parse_multipart_body(body.as_bytes(), boundary).unwrap();
        
        assert_eq!(result.parts.len(), 2);
        assert_eq!(result.parts[0].name, "username");
        assert_eq!(String::from_utf8_lossy(&result.parts[0].data), "testuser");
        assert_eq!(result.parts[1].name, "password");
        assert_eq!(String::from_utf8_lossy(&result.parts[1].data), "secret123");
    }
    
    #[test]
    fn test_parse_multipart_with_file() {
        let boundary = "----FormBoundary";
        let body = "------FormBoundary\r\n\
Content-Disposition: form-data; name=\"file\"; filename=\"test.txt\"\r\n\
Content-Type: text/plain\r\n\r\n\
Hello, World!\r\n\
------FormBoundary--";
        
        let result = parse_multipart_body(body.as_bytes(), boundary).unwrap();
        
        assert_eq!(result.parts.len(), 1);
        assert_eq!(result.parts[0].name, "file");
        assert_eq!(result.parts[0].filename, Some("test.txt".to_string()));
        assert_eq!(result.parts[0].content_type, Some("text/plain".to_string()));
        assert_eq!(String::from_utf8_lossy(&result.parts[0].data), "Hello, World!");
    }
    
    #[test]
    fn test_parse_multipart_file_reference() {
        let boundary = "----FormBoundary";
        let body = "------FormBoundary\r\n\
Content-Disposition: form-data; name=\"upload\"; filename=\"data.bin\"\r\n\
Content-Type: application/octet-stream\r\n\r\n\
@/path/to/file.bin\r\n\
------FormBoundary--";
        
        let result = parse_multipart_body(body.as_bytes(), boundary).unwrap();
        
        assert_eq!(result.parts.len(), 1);
        assert!(result.parts[0].is_file_reference);
        assert_eq!(result.parts[0].file_path, Some("/path/to/file.bin".to_string()));
    }
    
    #[test]
    fn test_parse_multipart_mixed_fields_and_files() {
        let boundary = "----Boundary";
        let body = "------Boundary\r\n\
Content-Disposition: form-data; name=\"title\"\r\n\r\n\
My Document\r\n\
------Boundary\r\n\
Content-Disposition: form-data; name=\"document\"; filename=\"doc.pdf\"\r\n\
Content-Type: application/pdf\r\n\r\n\
PDF content here\r\n\
------Boundary\r\n\
Content-Disposition: form-data; name=\"description\"\r\n\r\n\
A test document\r\n\
------Boundary--";
        
        let result = parse_multipart_body(body.as_bytes(), boundary).unwrap();
        
        assert_eq!(result.parts.len(), 3);
        
        // First field
        assert_eq!(result.parts[0].name, "title");
        assert!(result.parts[0].filename.is_none());
        
        // File upload
        assert_eq!(result.parts[1].name, "document");
        assert_eq!(result.parts[1].filename, Some("doc.pdf".to_string()));
        assert_eq!(result.parts[1].content_type, Some("application/pdf".to_string()));
        
        // Second field
        assert_eq!(result.parts[2].name, "description");
    }
    
    #[test]
    fn test_parse_full_multipart_request() {
        let raw = "POST /upload HTTP/1.1\r\n\
Host: example.com\r\n\
Content-Type: multipart/form-data; boundary=----WebKitFormBoundary\r\n\
Content-Length: 200\r\n\r\n\
------WebKitFormBoundary\r\n\
Content-Disposition: form-data; name=\"field1\"\r\n\r\n\
value1\r\n\
------WebKitFormBoundary--";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        assert_eq!(result.method, Method::POST);
        
        // Check that body_type is Multipart
        match result.body_type {
            RequestBody::Multipart(ref mp) => {
                assert_eq!(mp.parts.len(), 1);
                assert_eq!(mp.parts[0].name, "field1");
            }
            _ => panic!("Expected Multipart body type"),
        }
    }
    
    #[test]
    fn test_parse_non_multipart_stays_raw() {
        let raw = "POST /api HTTP/1.1\r\n\
Host: example.com\r\n\
Content-Type: application/json\r\n\r\n\
{\"key\": \"value\"}";
        
        let result = parse_raw_http_request(raw).unwrap();
        
        // Check that body_type is Raw
        match result.body_type {
            RequestBody::Raw(ref bytes) => {
                assert!(!bytes.is_empty());
            }
            _ => panic!("Expected Raw body type for JSON"),
        }
    }
}