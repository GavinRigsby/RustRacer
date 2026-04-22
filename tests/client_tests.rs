use rustrace::client::*;
use std::time::Duration;

/// Test client configuration building
#[cfg(test)]
mod client_config_tests {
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
    fn test_client_config_defaults() {
        let config = ClientConfig::new();
        assert_eq!(config.timeout, Duration::from_secs(30));
        assert!(matches!(config.connection_mode, ConnectionMode::Shared));
        assert!(!config.http2_enabled);
        assert!(config.cookies_enabled); // Enabled by default
        assert!(!config.insecure);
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

    #[test]
    fn test_http2_configuration() {
        let config = ClientConfig::new().with_http2_enabled(true);
        let client = config.build_client();
        assert!(client.is_ok());
        assert!(config.http2_enabled);
    }

    #[test]
    fn test_insecure_configuration() {
        let config = ClientConfig::new().with_insecure(true);
        let client = config.build_client();
        assert!(client.is_ok());
        assert!(config.insecure);
    }

    #[test]
    fn test_timeout_configuration() {
        let config = ClientConfig::new().with_timeout(Duration::from_secs(5));
        assert_eq!(config.timeout, Duration::from_secs(5));
        
        let config = ClientConfig::new().with_timeout(Duration::from_millis(500));
        assert_eq!(config.timeout, Duration::from_millis(500));
    }

    #[test]
    fn test_connection_mode_parsing() {
        let config = ClientConfig::new().with_connection_mode("shared");
        assert!(matches!(config.connection_mode, ConnectionMode::Shared));
        
        let config = ClientConfig::new().with_connection_mode("fresh");
        assert!(matches!(config.connection_mode, ConnectionMode::Fresh));
        
        let config = ClientConfig::new().with_connection_mode("SHARED"); // Case insensitive
        assert!(matches!(config.connection_mode, ConnectionMode::Shared));
        
        let _config = ClientConfig::new().with_connection_mode("invalid"); // Should default
        // Implementation dependent - might default to shared or return error
    }
}

/// Test proxy configuration
#[cfg(test)]
mod proxy_config_tests {
    use super::*;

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
    fn test_proxy_parse_https_url() {
        let proxy = ProxyConfig::parse("https://secure-proxy.example.com:3128").unwrap();
        assert_eq!(proxy.url, "https://secure-proxy.example.com:3128");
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
        let proxy = ProxyConfig::parse("http://user:password@proxy.example.com:8080").unwrap();
        assert_eq!(proxy.url, "http://proxy.example.com:8080");
        assert_eq!(proxy.username, Some("user".to_string()));
        assert_eq!(proxy.password, Some("password".to_string()));
    }

    #[test]
    fn test_proxy_parse_localhost_variations() {
        let proxy = ProxyConfig::parse("localhost:8080").unwrap();
        assert_eq!(proxy.url, "http://localhost:8080");
        
        let proxy = ProxyConfig::parse("127.0.0.1:3128").unwrap();
        assert_eq!(proxy.url, "http://127.0.0.1:3128");
        
        let proxy = ProxyConfig::parse("[::1]:8080").unwrap();
        assert_eq!(proxy.url, "http://[::1]:8080");
    }

    #[test]
    fn test_proxy_parse_invalid_formats() {
        // Missing port
        let _result = ProxyConfig::parse("proxy.example.com");
        // Implementation dependent - might succeed with default port or fail
        
        // Invalid protocol
        let _result = ProxyConfig::parse("ftp://proxy.example.com:8080");
        // Should either reject or convert to http
        
        // Malformed URL
        let result = ProxyConfig::parse("not-a-url");
        // Should fail
        assert!(result.is_err());
    }

    #[test]
    fn test_proxy_special_characters_in_credentials() {
        let proxy = ProxyConfig::parse("user%40domain.com:p%40ssw0rd@proxy.example.com:8080").unwrap();
        // Should handle URL-encoded characters in username/password
        assert!(proxy.username.is_some());
        assert!(proxy.password.is_some());
    }

    #[test]
    fn test_proxy_empty_credentials() {
        let proxy = ProxyConfig::parse(":@proxy.example.com:8080").unwrap();
        assert_eq!(proxy.username, Some("".to_string()));
        assert_eq!(proxy.password, Some("".to_string()));
    }

    #[test]
    fn test_proxy_username_only() {
        let proxy = ProxyConfig::parse("user@proxy.example.com:8080").unwrap();
        assert_eq!(proxy.username, Some("user".to_string()));
        assert_eq!(proxy.password, Some("".to_string())); // Empty password
    }
}

/// Test connection modes and client building
#[cfg(test)]
mod connection_mode_tests {
    use super::*;

    #[test]
    fn test_connection_mode_enum() {
        let shared = ConnectionMode::Shared;
        let fresh = ConnectionMode::Fresh;
        
        // Test that they're different
        assert_ne!(
            std::mem::discriminant(&shared),
            std::mem::discriminant(&fresh)
        );
    }

    #[test]
    fn test_client_building_with_different_modes() {
        // Shared mode should reuse connections
        let shared_config = ClientConfig::new().with_connection_mode("shared");
        let client1 = shared_config.build_client();
        let client2 = shared_config.build_client();
        assert!(client1.is_ok());
        assert!(client2.is_ok());
        
        // Fresh mode should create new connections
        let fresh_config = ClientConfig::new().with_connection_mode("fresh");
        let client3 = fresh_config.build_client();
        let client4 = fresh_config.build_client();
        assert!(client3.is_ok());
        assert!(client4.is_ok());
    }

    #[test]
    fn test_client_with_all_features_enabled() {
        let config = ClientConfig::new()
            .with_timeout(Duration::from_secs(60))
            .with_connection_mode("shared")
            .with_http2_enabled(true)
            .with_cookies_enabled(true)
            .with_insecure(false);
            
        let client = config.build_client();
        assert!(client.is_ok());
    }

    #[test]
    fn test_client_with_minimal_config() {
        let config = ClientConfig::new()
            .with_timeout(Duration::from_secs(1))
            .with_connection_mode("fresh")
            .with_http2_enabled(false)
            .with_cookies_enabled(false);
            
        let client = config.build_client();
        assert!(client.is_ok());
    }

    #[test]
    fn test_client_with_proxy() {
        let proxy = ProxyConfig::parse("http://localhost:8080").unwrap();
        let config = ClientConfig::new().with_proxy(Some(proxy));
        
        let _client = config.build_client();
        // May fail if no proxy server is running, but should not panic
        // Implementation dependent whether it validates proxy connectivity
    }

    #[test]
    fn test_client_with_invalid_proxy() {
        let proxy = ProxyConfig {
            url: "invalid://not-a-real-proxy:99999".to_string(),
            username: None,
            password: None,
        };
        let config = ClientConfig::new().with_proxy(Some(proxy));
        
        let _client = config.build_client();
        // Should either build successfully (validation deferred) or fail gracefully
        // Should not panic
    }
}

/// Test edge cases and error conditions
#[cfg(test)]
mod client_edge_cases {
    use super::*;

    #[test]
    fn test_zero_timeout() {
        let config = ClientConfig::new().with_timeout(Duration::from_secs(0));
        let _client = config.build_client();
        // Should either succeed with immediate timeout or fail gracefully
        // Should not panic
    }

    #[test]
    fn test_very_long_timeout() {
        let config = ClientConfig::new().with_timeout(Duration::from_secs(3600)); // 1 hour
        let client = config.build_client();
        assert!(client.is_ok());
    }

    #[test]
    fn test_configuration_chaining() {
        let config = ClientConfig::new()
            .with_timeout(Duration::from_secs(30))
            .with_connection_mode("shared")
            .with_http2_enabled(true)
            .with_cookies_enabled(false)
            .with_insecure(true)
            .with_timeout(Duration::from_secs(15)); // Override previous timeout
            
        assert_eq!(config.timeout, Duration::from_secs(15));
        assert!(config.http2_enabled);
        assert!(!config.cookies_enabled);
        assert!(config.insecure);
    }

    #[test]
    fn test_client_config_cloning() {
        let config1 = ClientConfig::new()
            .with_timeout(Duration::from_secs(30))
            .with_connection_mode("shared");
            
        let config2 = config1.clone();
        
        assert_eq!(config1.timeout, config2.timeout);
        // Both configs should be able to build clients independently
        let client1 = config1.build_client();
        let client2 = config2.build_client();
        assert!(client1.is_ok());
        assert!(client2.is_ok());
    }

    #[test]
    fn test_concurrent_client_building() {
        use std::sync::Arc;
        use std::thread;
        
        let config = Arc::new(
            ClientConfig::new()
                .with_connection_mode("shared")
                .with_timeout(Duration::from_secs(10))
        );
        
        let handles: Vec<_> = (0..5).map(|_| {
            let config = config.clone();
            thread::spawn(move || {
                config.build_client()
            })
        }).collect();
        
        for handle in handles {
            let result = handle.join().unwrap();
            assert!(result.is_ok());
        }
    }
}