use crate::models::{PhpSettings, Site, SiteType, VarnishConfig, VhostTemplate};
use tera::{Context, Tera};

pub fn render_vhost(site: &Site, ssl_cert_path: Option<(&str, &str)>) -> String {
    render_vhost_with_wp_multisite(site, ssl_cert_path, None)
}

pub fn render_vhost_with_wp_multisite(
    site: &Site,
    ssl_cert_path: Option<(&str, &str)>,
    wp_multisite: Option<&str>,
) -> String {
    let mut domains = vec![site.domain.clone()];
    if wp_multisite == Some("subdomain") {
        let wildcard = format!("*.{}", site.domain);
        if !site.aliases.iter().any(|a| a == &wildcard) {
            domains.push(wildcard);
        }
    }
    domains.extend(site.aliases.clone());
    let server_names = domains.join(" ");

    let php_socket = site
        .php_settings
        .as_ref()
        .map(|p| format!("unix:/run/php/php{}-fpm-{}.sock", p.version, site.site_user))
        .unwrap_or_else(|| format!("unix:/run/php/php8.4-fpm-{}.sock", site.site_user));

    let listen_port = if site.varnish.enabled { 8080 } else { 80 };
    let app_port = site.app_port.unwrap_or(3000);
    let proxy_url = site
        .proxy_url
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}", app_port));

    let effective_root = match site.vhost_template.public_subdir() {
        Some(sub) => format!("{}/{}", site.root_dir, sub),
        None => site.root_dir.clone(),
    };

    let mut ctx = Context::new();
    ctx.insert("domain", &site.domain);
    ctx.insert("server_names", &server_names);
    ctx.insert("site_user", &site.site_user);
    ctx.insert("root_dir", &site.root_dir);
    ctx.insert("effective_root", &effective_root);
    ctx.insert("listen_port", &listen_port);
    ctx.insert("php_socket", &php_socket);
    ctx.insert("app_port", &app_port);
    ctx.insert("proxy_url", &proxy_url);
    ctx.insert("http3", &site.http3_enabled);
    ctx.insert("pagespeed", &site.pagespeed_enabled);
    ctx.insert("basic_auth", &site.security.basic_auth_enabled);
    ctx.insert("ip_blocklist", &site.security.ip_blocklist);
    ctx.insert("bot_blocklist", &site.security.bot_blocklist);
    ctx.insert("has_ssl", &ssl_cert_path.is_some());
    if let Some((cert, key)) = ssl_cert_path {
        ctx.insert("ssl_cert", cert);
        ctx.insert("ssl_key", key);
    } else {
        ctx.insert("ssl_cert", "");
        ctx.insert("ssl_key", "");
    }

    let location_block = if !site.enabled {
        r#"  location / {
    add_header Retry-After 3600 always;
    return 503;
  }"#
    } else {
        match (&site.site_type, &site.vhost_template) {
        (SiteType::NodeJs, _) | (SiteType::Python, _) | (SiteType::ReverseProxy, _) => {
            r#"  location / {
    proxy_pass {{ proxy_url }};
    proxy_http_version 1.1;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
  }"#
        }
        (SiteType::StaticHtml, _) => {
            r#"  index index.html index.htm;
  location / {
    try_files $uri $uri/ /index.html;
  }
  location ~* \.(?:css|js|jpg|jpeg|gif|png|webp|avif|svg|ico|woff2?|ttf|eot)$ {
    expires 30d;
    add_header Cache-Control "public, no-transform";
    access_log off;
    try_files $uri =404;
  }"#
        }
        (_, VhostTemplate::Laravel | VhostTemplate::Symfony | VhostTemplate::CodeIgniter | VhostTemplate::CakePhp | VhostTemplate::Yii | VhostTemplate::Contao | VhostTemplate::Laminas | VhostTemplate::Neos | VhostTemplate::Slim | VhostTemplate::Typo3 | VhostTemplate::Drupal) => {
            r#"  index index.php index.html;
  location / {
    try_files $uri $uri/ /index.php?$query_string;
  }
  location ~ \.php$ {
    include fastcgi_params;
    fastcgi_intercept_errors on;
    fastcgi_index index.php;
    fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
    fastcgi_buffers 16 16k;
    fastcgi_buffer_size 32k;
    fastcgi_read_timeout 300;
    fastcgi_pass {{ php_socket }};
  }"#
        }
        (_, VhostTemplate::Magento | VhostTemplate::Shopware) => {
            r#"  index index.php;
  location / {
    try_files $uri $uri/ /index.php$is_args$args;
  }
  location ~ \.php$ {
    include fastcgi_params;
    fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
    fastcgi_buffers 16 16k;
    fastcgi_buffer_size 32k;
    fastcgi_read_timeout 300;
    fastcgi_pass {{ php_socket }};
  }"#
        }
        _ => {
            if wp_multisite == Some("subdirectory") {
                r#"  index index.php index.html;
  if (!-e $request_filename) {
    rewrite /wp-admin$ $scheme://$host$uri/ permanent;
    rewrite ^(/[^/]+)?(/wp-.*) $2 last;
    rewrite ^(/[^/]+)?(/.*\.php)$ $2 last;
  }
  location / {
    try_files $uri $uri/ /index.php?$args;
  }
  location ~* \.(?:css|js|jpg|jpeg|gif|png|webp|avif|svg|ico|woff2?|ttf|eot)$ {
    expires 30d;
    add_header Cache-Control "public, no-transform";
    access_log off;
    try_files $uri /index.php?$args;
  }
  location ~ \.php$ {
    include fastcgi_params;
    fastcgi_intercept_errors on;
    fastcgi_index index.php;
    fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
    fastcgi_buffers 16 16k;
    fastcgi_buffer_size 32k;
    fastcgi_read_timeout 300;
    fastcgi_pass {{ php_socket }};
  }"#
            } else {
                r#"  index index.php index.html;
  location / {
    try_files $uri $uri/ /index.php?$args;
  }
  location ~* \.(?:css|js|jpg|jpeg|gif|png|webp|avif|svg|ico|woff2?|ttf|eot)$ {
    expires 30d;
    add_header Cache-Control "public, no-transform";
    access_log off;
    try_files $uri /index.php?$args;
  }
  location ~ \.php$ {
    include fastcgi_params;
    fastcgi_intercept_errors on;
    fastcgi_index index.php;
    fastcgi_param SCRIPT_FILENAME $document_root$fastcgi_script_name;
    fastcgi_buffers 16 16k;
    fastcgi_buffer_size 32k;
    fastcgi_read_timeout 300;
    fastcgi_pass {{ php_socket }};
  }"#
            }
        }
    }
    };

    let varnish_frontend = if site.varnish.enabled {
        r#"server {
  listen 80;
  listen [::]:80;
{% if has_ssl %}
  listen 443 ssl http2;
  listen [::]:443 ssl http2;
{% if http3 %}
  listen 443 quic reuseport;
  add_header Alt-Svc 'h3=":443"; ma=86400';
{% endif %}
  ssl_certificate {{ ssl_cert }};
  ssl_certificate_key {{ ssl_key }};
  ssl_protocols TLSv1.2 TLSv1.3;
{% endif %}
  server_name {{ server_names }};
  client_max_body_size 128M;

  location / {
    proxy_pass http://127.0.0.1:6081;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
  }
}

"#
    } else {
        ""
    };

    let backend_ssl_block = if site.varnish.enabled {
        ""
    } else {
        r#"{% if has_ssl %}
  listen 443 ssl http2;
  listen [::]:443 ssl http2;
{% if http3 %}
  listen 443 quic reuseport;
  add_header Alt-Svc 'h3=":443"; ma=86400';
{% endif %}
  ssl_certificate {{ ssl_cert }};
  ssl_certificate_key {{ ssl_key }};
  ssl_protocols TLSv1.2 TLSv1.3;
{% endif %}
"#
    };

    let mut security_locations = String::from(
        r#"  location ~ /\.(?!well-known) {
    deny all;
    access_log off;
    log_not_found off;
  }"#,
    );
    if !matches!(
        site.site_type,
        SiteType::NodeJs | SiteType::Python | SiteType::ReverseProxy
    ) {
        security_locations.push_str(
            r#"
  location ~* \.(?:sql|bak|old|orig|swp)$ {
    deny all;
    access_log off;
    log_not_found off;
  }"#,
        );
    }
    let is_wordpress = site.site_type == SiteType::WordPress
        || matches!(
            site.vhost_template,
            VhostTemplate::WordPress | VhostTemplate::WooCommerce
        );
    if is_wordpress {
        security_locations.push_str(
            r#"
  location = /xmlrpc.php {
    deny all;
    access_log off;
    log_not_found off;
  }
  location = /wp-config.php {
    deny all;
    access_log off;
    log_not_found off;
  }
  location ~* /(?:uploads|files)/.*\.php$ {
    deny all;
    access_log off;
    log_not_found off;
  }"#,
        );
    }

    let template_str = format!(
        r#"{varnish_frontend}server {{
  listen {listen_port};
  listen [::]:{listen_port};
{backend_ssl_block}  server_name {{{{ server_names }}}};
  root {{{{ effective_root }}}};
  client_max_body_size 128M;

  access_log /home/{{{{ site_user }}}}/logs/nginx/access.log;
  error_log /home/{{{{ site_user }}}}/logs/nginx/error.log;

  gzip on;
  gzip_vary on;
  gzip_comp_level 5;
  gzip_min_length 256;
  gzip_types text/plain text/css application/json application/javascript text/xml application/xml application/xml+rss text/javascript image/svg+xml;

{{% if basic_auth %}}
  auth_basic "Restricted Area";
  auth_basic_user_file /home/{{{{ site_user }}}}/.htpasswd;
{{% endif %}}
{{% for ip in ip_blocklist %}}
  deny {{{{ ip }}}};
{{% endfor %}}
{{% if bot_blocklist | length > 0 %}}
  if ($http_user_agent ~* ({{{{ bot_blocklist | join(sep="|") }}}})) {{
    return 403;
  }}
{{% endif %}}
{{% if pagespeed %}}
  # PageSpeed module is not bundled in Ubuntu NGINX; use WordPress cache/minify + Gzip
{{% endif %}}

{security_locations}

{location_block}
}}
"#,
        varnish_frontend = varnish_frontend,
        listen_port = listen_port,
        backend_ssl_block = backend_ssl_block,
        security_locations = security_locations,
        location_block = location_block
    );

    let rendered = Tera::one_off(&template_str, &ctx, false).unwrap_or_else(|_| template_str);
    preserve_custom_vhost_block(&site.vhost_content, rendered)
}

fn extract_custom_vhost_block(vhost: &str) -> Option<String> {
    const START_MARK: &str = "# BEGIN NUVRA CUSTOM";
    const END_MARK: &str = "# END NUVRA CUSTOM";
    let start = vhost.find(START_MARK)?;
    let rest = &vhost[start..];
    let end_rel = rest.find(END_MARK)?;
    let end = start + end_rel + END_MARK.len();
    Some(vhost[start..end].trim().to_string())
}

fn preserve_custom_vhost_block(existing_vhost: &str, rendered: String) -> String {
    let Some(custom_block) = extract_custom_vhost_block(existing_vhost) else {
        return rendered;
    };
    if rendered.contains("# BEGIN NUVRA CUSTOM") {
        return rendered;
    }
    if let Some(pos) = rendered.rfind('}') {
        let (head, tail) = rendered.split_at(pos);
        format!("{}\n  {}\n{}", head.trim_end(), custom_block, tail)
    } else {
        format!("{}\n{}\n", rendered, custom_block)
    }
}

fn sanitize_fpm_settings(raw: &str) -> String {
    const ALLOWED_KEYS: &[&str] = &[
        "pm",
        "pm.max_children",
        "pm.start_servers",
        "pm.min_spare_servers",
        "pm.max_spare_servers",
        "pm.max_requests",
        "pm.process_idle_timeout",
    ];
    let mut lines = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if ALLOWED_KEYS.contains(&key)
                && !val.is_empty()
                && val.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            {
                lines.push(format!("{} = {}", key, val));
            }
        }
    }
    if lines.is_empty() {
        "pm = ondemand\npm.max_children = 10\npm.process_idle_timeout = 10s".to_string()
    } else {
        lines.join("\n")
    }
}

fn sanitize_additional_ini(raw: &str) -> String {
    let mut lines = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with(';') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            let allowed_prefix = key.starts_with("php_value[") || key.starts_with("php_flag[");
            if allowed_prefix
                && key.ends_with(']')
                && !key.contains("open_basedir")
                && !key.contains("disable_functions")
                && !key.contains("auto_prepend_file")
                && !key.contains("auto_append_file")
                && !val.contains('\0')
                && !val.contains('\n')
                && !val.contains('\r')
            {
                lines.push(format!("{} = {}", key, val));
            }
        }
    }
    lines.join("\n")
}

pub fn render_php_fpm_pool(site_user: &str, php: &PhpSettings) -> String {
    let mut fpm = sanitize_fpm_settings(&php.fpm_settings);
    let extra = sanitize_additional_ini(&php.additional_ini);
    if fpm.contains("pm = dynamic") && !fpm.contains("pm.min_spare_servers") {
        if !fpm.contains("pm.start_servers") {
            fpm.push_str("\npm.start_servers = 2");
        }
        fpm.push_str("\npm.min_spare_servers = 1");
        if !fpm.contains("pm.max_spare_servers") {
            fpm.push_str("\npm.max_spare_servers = 3");
        }
    }
    format!(
        r#"[{site_user}]
user = {site_user}
group = {site_user}
listen = /run/php/php{ver}-fpm-{site_user}.sock
listen.owner = www-data
listen.group = www-data
listen.mode = 0660
{fpm}
php_admin_value[memory_limit] = {mem}
php_admin_value[max_execution_time] = {exec_t}
php_admin_value[max_input_time] = {input_t}
php_admin_value[max_input_vars] = {input_v}
php_admin_value[post_max_size] = {post_sz}
php_admin_value[upload_max_filesize] = {up_sz}
php_admin_value[opcache.enable] = 1
php_admin_value[opcache.validate_timestamps] = 1
php_admin_value[opcache.revalidate_freq] = 1
php_admin_value[opcache.memory_consumption] = 128
php_admin_value[opcache.interned_strings_buffer] = 16
php_admin_value[opcache.max_accelerated_files] = 10000
php_admin_value[realpath_cache_size] = 4096K
php_admin_value[realpath_cache_ttl] = 5
{extra}
"#,
        site_user = site_user,
        ver = php.version,
        fpm = fpm,
        mem = php.memory_limit,
        exec_t = php.max_execution_time,
        input_t = php.max_input_time,
        input_v = php.max_input_vars,
        post_sz = php.post_max_size,
        up_sz = php.upload_max_filesize,
        extra = extra,
    )
}

pub fn render_varnish_vcl(domain: &str, cfg: &VarnishConfig) -> String {
    let clean = |s: &str| -> String {
        s.chars()
            .filter(|&c| c != '"' && c != '\n' && c != '\r' && c != '\0' && c != ';')
            .collect::<String>()
            .trim()
            .to_string()
    };
    let excludes: Vec<String> = cfg.excludes.iter().map(|s| clean(s)).filter(|s| !s.is_empty()).collect();
    let params: Vec<String> = cfg.excluded_params.iter().map(|s| clean(s)).filter(|s| !s.is_empty()).collect();
    let ex_pat = if excludes.is_empty() { "/wp-admin".to_string() } else { excludes.join("|") };
    let pr_pat = if params.is_empty() { "utm_source".to_string() } else { params.join("|") };
    let clean_dom = clean(domain);
    format!(
        r#"# Varnish VCL for {domain}
sub vcl_recv {{
    if (req.http.host == "{domain}" || req.http.host == "www.{domain}") {{
        if (req.url ~ "^({excludes})") {{
            return (pass);
        }}
        set req.url = regsuball(req.url, "([?&])({params})=[^&]*", "\1");
    }}
}}
sub vcl_backend_response {{
    if (bereq.http.host == "{domain}" || bereq.http.host == "www.{domain}") {{
        set beresp.ttl = {ttl}s;
    }}
}}
"#,
        domain = clean_dom,
        excludes = ex_pat,
        params = pr_pat,
        ttl = cfg.cache_lifetime,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{SiteSecurity, VarnishConfig};

    fn sample_site(site_type: SiteType, vhost_template: VhostTemplate) -> Site {
        Site {
            id: "1".into(),
            domain: "example.com".into(),
            aliases: vec![],
            site_type,
            vhost_template,
            site_user: "exuser".into(),
            root_dir: "/home/exuser/htdocs".into(),
            app_port: Some(3000),
            proxy_url: None,
            runtime_version: None,
            enabled: true,
            pagespeed_enabled: false,
            http3_enabled: false,
            php_settings: None,
            security: SiteSecurity::default(),
            varnish: VarnishConfig::default(),
            vhost_content: String::new(),
            wp_title: None,
            wp_admin_user: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn test_single_root_directive_for_laravel_and_magento() {
        let laravel = render_vhost(&sample_site(SiteType::Php, VhostTemplate::Laravel), None);
        assert_eq!(laravel.matches("\n  root ").count(), 1);
        assert!(laravel.contains("root /home/exuser/htdocs/public;"));

        let magento = render_vhost(&sample_site(SiteType::Php, VhostTemplate::Magento), None);
        assert_eq!(magento.matches("\n  root ").count(), 1);
        assert!(magento.contains("root /home/exuser/htdocs/pub;"));
    }

    #[test]
    fn test_custom_vhost_block_is_preserved_across_rerender() {
        let mut site = sample_site(SiteType::WordPress, VhostTemplate::WordPress);
        site.vhost_content = "server {\n  # BEGIN NUVRA CUSTOM\n  add_header X-Custom-Rule \"kept\";\n  # END NUVRA CUSTOM\n}".to_string();
        let rerendered = render_vhost(&site, None);
        assert!(rerendered.contains("# BEGIN NUVRA CUSTOM"));
        assert!(rerendered.contains("add_header X-Custom-Rule \"kept\";"));
        assert!(rerendered.contains("# END NUVRA CUSTOM"));
        assert!(!rerendered.contains("pagespeed on;"));
    }

    #[test]
    fn test_vhost_security_and_fastcgi_hardening() {
        let wp = render_vhost(&sample_site(SiteType::WordPress, VhostTemplate::WordPress), None);
        assert!(wp.contains("fastcgi_buffers 16 16k;"));
        assert!(wp.contains("fastcgi_buffer_size 32k;"));
        assert!(wp.contains("fastcgi_read_timeout 300;"));
        assert!(wp.contains("location ~ /\\.(?!well-known)"));
        assert!(wp.contains("location ~* \\.(?:sql|bak|old|orig|swp)$"));
        assert!(wp.contains("location = /xmlrpc.php"));
        assert!(wp.contains("location = /wp-config.php"));
        assert!(wp.contains("location ~* /(?:uploads|files)/.*\\.php$"));
        // Security regex rules must appear BEFORE `location ~ \.php$` so NGINX evaluates them first
        let uploads_deny_idx = wp.find("location ~* /(?:uploads|files)/.*\\.php$").unwrap();
        let php_idx = wp.find("location ~ \\.php$").unwrap();
        assert!(uploads_deny_idx < php_idx);

        let laravel = render_vhost(&sample_site(SiteType::Php, VhostTemplate::Laravel), None);
        assert!(laravel.contains("fastcgi_buffers 16 16k;"));
        assert!(laravel.contains("location ~* \\.(?:sql|bak|old|orig|swp)$"));
        assert!(!laravel.contains("xmlrpc.php"));

        let node = render_vhost(&sample_site(SiteType::NodeJs, VhostTemplate::NodeJs), None);
        assert!(!node.contains("xmlrpc.php"));
        assert!(!node.contains("fastcgi_buffers"));
    }
}
