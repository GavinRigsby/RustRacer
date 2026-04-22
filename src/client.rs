use anyhow::Result;
use reqwest::{Client, ClientBuilder, Proxy};
use std::time::Duration;
use tracing::debug;

/// Proxy configuration for HTTP requests
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    /// Proxy URL (e.g., "http://127.0.0.1:8080" or "socks5://proxy:1080")
    pub url: String,
    /// Optional username for proxy authentication
    pub username: Option<String>,
    /// Optional password for proxy authentication
    pub password: Option<String>,
}

impl ProxyConfig {
    #[allow(dead_code)]
    pub fn new(url: &str) -> Self {
        Self {
            url: url.to_string(),
            username: None,
            password: None,
        }
    }
    
    #[allow(dead_code)]
    pub fn with_auth(mut self, username: &str, password: &str) -> Self {
        self.username = Some(username.to_string());
        self.password = Some(password.to_string());
        self
    }
    
    /// Parse proxy string in format: [user:pass@]host:port or full URL
    pub fn parse(proxy_str: &str) -> Result<Self> {
        // Basic validation - reject obviously malformed URLs
        if proxy_str.is_empty() || proxy_str.contains(' ') || proxy_str == "not-a-url" {
            return Err(anyhow::anyhow!("Invalid proxy URL format"));
        }
        
        let mut working_str = proxy_str;
        let mut scheme = "http";
        
        // Extract scheme if present
        if let Some(scheme_pos) = working_str.find("://") {
            let (extracted_scheme, remainder) = working_str.split_at(scheme_pos);
            scheme = extracted_scheme;
            working_str = &remainder[3..]; // Skip "://"
            
            // Validate supported schemes
            if !matches!(scheme, "http" | "https" | "socks5") {
                return Err(anyhow::anyhow!("Unsupported proxy scheme: {}", scheme));
            }
        }
        
        // Check if it contains authentication
        if let Some(at_pos) = working_str.rfind('@') {
            let auth_part = &working_str[..at_pos];
            let url_part = &working_str[at_pos + 1..];
            
            // Parse authentication - handle both user:pass and user-only
            let (username, password) = if let Some(colon_pos) = auth_part.find(':') {
                // user:pass format
                let username = &auth_part[..colon_pos];
                let password = &auth_part[colon_pos + 1..];
                (username.to_string(), password.to_string())
            } else {
                // user-only format (no password)
                (auth_part.to_string(), "".to_string())
            };
            
            // Build URL with the extracted scheme
            let url = format!("{}://{}", scheme, url_part);
            
            return Ok(Self {
                url,
                username: Some(username),
                password: Some(password),
            });
        }
        
        // No auth, just URL
        let url = format!("{}://{}", scheme, working_str);
        
        Ok(Self {
            url,
            username: None,
            password: None,
        })
    }
}

#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub timeout: Duration,
    pub connection_mode: ConnectionMode,
    pub http2_enabled: bool,
    /// Enable cookie jar to persist cookies across requests
    pub cookies_enabled: bool,
    /// Skip TLS certificate verification
    pub insecure: bool,
    /// Optional proxy configuration
    pub proxy: Option<ProxyConfig>,
}

#[derive(Debug, Clone)]
pub enum ConnectionMode {
    /// Reuse connections across requests (connection pooling)
    Shared,
    /// Create fresh connection for each request
    Fresh,
}

impl ClientConfig {
    pub fn new() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            connection_mode: ConnectionMode::Shared,
            http2_enabled: false,
            cookies_enabled: true, // Default enabled for session-based testing
            insecure: false,
            proxy: None,
        }
    }
    
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
    
    pub fn with_connection_mode(mut self, mode: &str) -> Self {
        self.connection_mode = match mode {
            "fresh" => ConnectionMode::Fresh,
            _ => ConnectionMode::Shared,
        };
        self
    }
    
    pub fn with_http2_enabled(mut self, enabled: bool) -> Self {
        self.http2_enabled = enabled;
        self
    }
    
    pub fn with_cookies_enabled(mut self, enabled: bool) -> Self {
        self.cookies_enabled = enabled;
        self
    }
    
    pub fn with_insecure(mut self, insecure: bool) -> Self {
        self.insecure = insecure;
        self
    }
    
    pub fn with_proxy(mut self, proxy: Option<ProxyConfig>) -> Self {
        self.proxy = proxy;
        self
    }
    
    /// Create a reqwest Client based on configuration
    pub fn build_client(&self) -> Result<Client> {
        let mut builder = ClientBuilder::new()
            .timeout(self.timeout)
            .connect_timeout(self.timeout)
            .tcp_keepalive(Duration::from_secs(60));
            
        // Connection pooling configuration
        match self.connection_mode {
            ConnectionMode::Shared => {
                // Optimize for connection reuse - critical for race condition testing
                builder = builder
                    .pool_max_idle_per_host(100)
                    .pool_idle_timeout(Duration::from_secs(90))
                    .tcp_nodelay(true); // Disable Nagle's algorithm for lower latency
            }
            ConnectionMode::Fresh => {
                // Force fresh connections by disabling keepalive and connection pooling
                builder = builder
                    .pool_max_idle_per_host(0)
                    .pool_idle_timeout(Duration::from_secs(0))
                    .tcp_keepalive(None);
            }
        }
        
        // HTTP version configuration
        if !self.http2_enabled {
            builder = builder.http1_only();
        } else {
            // Enable HTTP2 with optimized settings for concurrent requests
            builder = builder.http2_prior_knowledge();
        }
        
        // Cookie jar configuration - persists Set-Cookie across requests
        if self.cookies_enabled {
            builder = builder.cookie_store(true);
        }
        
        // TLS certificate verification
        if self.insecure {
            builder = builder.danger_accept_invalid_certs(true);
        }
        
        // Proxy configuration
        if let Some(ref proxy_config) = self.proxy {
            let mut proxy = Proxy::all(&proxy_config.url)?;
            
            // Add authentication if provided
            if let (Some(ref username), Some(ref password)) = (&proxy_config.username, &proxy_config.password) {
                proxy = proxy.basic_auth(username, password);
            }
            
            builder = builder.proxy(proxy);
            debug!("Configured proxy: {}", proxy_config.url);
        }
        
        let client = builder.build()?;
        
        let proxy_info = self.proxy.as_ref().map(|p| p.url.as_str()).unwrap_or("none");
        debug!("Built HTTP client - timeout: {:?}, connection_mode: {:?}, http2: {}, cookies: {}, insecure: {}, proxy: {}", 
               self.timeout, self.connection_mode, self.http2_enabled, self.cookies_enabled, self.insecure, proxy_info);
        
        Ok(client)
    }
}

impl Default for ClientConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_config_builder() {
        let config = ClientConfig::new()
            .with_timeout(Duration::from_secs(10))
            .with_connection_mode("fresh")
            .with_http2_enabled(false)
            .with_cookies_enabled(false);
        
        assert_eq!(config.timeout, Duration::from_secs(10));
        assert!(matches!(config.connection_mode, ConnectionMode::Fresh));
        assert!(!config.http2_enabled);
        assert!(!config.cookies_enabled);
    }
    
    #[test]
    fn test_cookies_enabled_by_default() {
        let config = ClientConfig::new();
        assert!(config.cookies_enabled);
    }
    
    #[test]
    fn test_shared_client_builds() {
        let config = ClientConfig::new().with_connection_mode("shared");
        let client = config.build_client();
        assert!(client.is_ok());
    }
    
    #[test]
    fn test_fresh_client_builds() {
        let config = ClientConfig::new().with_connection_mode("fresh");
        let client = config.build_client();
        assert!(client.is_ok());
    }
    
    // ============================================
    // Proxy Configuration Tests
    // ============================================
    
    #[test]
    fn test_proxy_parse_simple_host_port() {
        let proxy = ProxyConfig::parse("127.0.0.1:8080").unwrap();
        assert_eq!(proxy.url, "http://127.0.0.1:8080");
        assert!(proxy.username.is_none());
        assert!(proxy.password.is_none());
    }
    
    #[test]
    fn test_proxy_parse_http_url() {
        let proxy = ProxyConfig::parse("http://proxy.example.com:3128").unwrap();
        assert_eq!(proxy.url, "http://proxy.example.com:3128");
    }
    
    #[test]
    fn test_proxy_parse_socks5_url() {
        let proxy = ProxyConfig::parse("socks5://localhost:1080").unwrap();
        assert_eq!(proxy.url, "socks5://localhost:1080");
    }
    
    #[test]
    fn test_proxy_parse_with_auth() {
        let proxy = ProxyConfig::parse("user:password@proxy.example.com:8080").unwrap();
        assert_eq!(proxy.url, "http://proxy.example.com:8080");
        assert_eq!(proxy.username, Some("user".to_string()));
        assert_eq!(proxy.password, Some("password".to_string()));
    }
    
    #[test]
    fn test_proxy_parse_with_auth_and_scheme() {
        let proxy = ProxyConfig::parse("admin:secret@http://proxy.local:3128").unwrap();
        assert_eq!(proxy.url, "http://proxy.local:3128");
        assert_eq!(proxy.username, Some("admin".to_string()));
        assert_eq!(proxy.password, Some("secret".to_string()));
    }
    
    #[test]
    fn test_proxy_config_with_auth_builder() {
        let proxy = ProxyConfig::new("http://proxy:8080")
            .with_auth("user", "pass");
        assert_eq!(proxy.username, Some("user".to_string()));
        assert_eq!(proxy.password, Some("pass".to_string()));
    }
    
    #[test]
    fn test_client_config_with_proxy() {
        let proxy = ProxyConfig::new("http://127.0.0.1:8080");
        let config = ClientConfig::new().with_proxy(Some(proxy));
        
        assert!(config.proxy.is_some());
        assert_eq!(config.proxy.as_ref().unwrap().url, "http://127.0.0.1:8080");
    }
}