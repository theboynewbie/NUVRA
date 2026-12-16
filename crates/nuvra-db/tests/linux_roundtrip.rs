//! Run only in a disposable VM prepared by scripts/test-linux.sh.
#![cfg(target_os = "linux")]
use nuvra_core::backend::{BackendError, BackendResult, RestoredUser, SqlDirectory, SqlEndpoint};
use nuvra_core::linux_backend::LinuxSystemBackend;
use nuvra_core::{BackupConfig, SystemBackend};
use nuvra_db::Db;

struct FailRegistration(Db);
impl SqlDirectory for FailRegistration {
    fn resolve(&self, name: &str, server: Option<&str>) -> BackendResult<Option<SqlEndpoint>> {
        self.0.resolve(name, server)
    }

    fn commit_restore(
        &self,
        _: &[nuvra_core::BackupSiteManifestEntry],
        _: &[RestoredUser],
    ) -> BackendResult<()> {
        Err(BackendError::CommandFailed(
            "fixture registration failure".into(),
        ))
    }
}
use std::{fs, path::Path, process::Command, sync::Arc};

#[test]
#[ignore = "requires the disposable Nuvra integration VM"]
fn linux_roundtrip() {
    assert_eq!(std::env::var("NUVRA_TEST_VM").as_deref(), Ok("nuvratest"));
    assert_eq!(
        fs::read_to_string("/etc/hostname").unwrap().trim(),
        "nuvratest"
    );
    let db = Db::open(Path::new("/var/lib/nuvra-test/nuvra.db")).unwrap();
    let backend =
        LinuxSystemBackend::new("/var/lib/nuvra-test".into()).with_directory(Arc::new(db.clone()));
    let site = db.get_site("roundtrip.test").unwrap();
    assert_eq!(site.site_user, "nvrtest");
    let records = db.list_site_databases(&site.id).unwrap();
    assert_eq!(records.len(), 2);
    let cfg: BackupConfig = serde_json::from_value(serde_json::json!({
        "include_databases": true, "remotes": [{
            "id":"roundtrip", "name":"FTP fixture", "kind":"ftp", "base_path":"snapshots",
            "ftp_host":"127.0.0.1", "ftp_port":2121, "ftp_protocol":"ftp",
            "ftp_user":"fixture", "ftp_password":"fixture"
        }]
    }))
    .unwrap();
    let file = Path::new(&site.root_dir).join("example.txt");
    fs::write(&file, "before").unwrap();
    let (_, name, _) = backend
        .run_site_backup_with_progress(&cfg, &site, &records, &[], true, 2, None, None)
        .unwrap();
    let snapshot = backend
        .list_backup_snapshots(&cfg)
        .unwrap()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap();
    let manifest = backend
        .inspect_backup_snapshot(&cfg, "roundtrip", &snapshot.rel_path)
        .unwrap();
    assert_eq!(manifest.sites[0].dumps.len(), 2);
    fs::write(&file, "after").unwrap();
    let query = |sql: &str| {
        let out = Command::new("mysql")
            .args(["-NB", "-e", sql])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    query("DELETE FROM nvrone.samples; DELETE FROM nvrtwo.samples;");
    let failing = LinuxSystemBackend::new("/var/lib/nuvra-test".into())
        .with_directory(Arc::new(FailRegistration(db.clone())));
    let err = failing
        .restore_backup_snapshot(
            &cfg,
            "roundtrip",
            &snapshot.rel_path,
            None,
            &[site.clone()],
            &records,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("fixture registration failure"),
        "{err}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "after");
    assert_eq!(
        query("SELECT COUNT(*) FROM nvrone.samples; SELECT COUNT(*) FROM nvrtwo.samples;"),
        "0\n0\n"
    );
    println!("ROLLBACK_OK");
    let restored = backend
        .restore_backup_snapshot(
            &cfg,
            "roundtrip",
            &snapshot.rel_path,
            None,
            &[site.clone()],
            &records,
        )
        .unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(fs::read_to_string(file).unwrap(), "before");
    assert_eq!(
        query("SELECT id FROM nvrone.samples; SELECT id FROM nvrtwo.samples;"),
        "1\n2\n"
    );
    println!("MULTI_DB_RESTORE_OK");
    let first = records.iter().find(|d| d.name == "nvrone").unwrap();
    assert_eq!(first.users[0].username, "nvroneapp");
    backend.drop_database_user("nvrone", "nvroneapp").unwrap();
    backend.drop_db("nvrone").unwrap();
    db.delete_database(&first.id).unwrap();
    let remaining = db.list_site_databases(&site.id).unwrap();
    backend
        .restore_backup_snapshot(
            &cfg,
            "roundtrip",
            &snapshot.rel_path,
            None,
            &[site.clone()],
            &remaining,
        )
        .unwrap();
    let rebuilt = db.list_site_databases(&site.id).unwrap();
    assert_eq!(rebuilt.len(), 2);
    assert_eq!(
        rebuilt.iter().find(|d| d.name == "nvrone").unwrap().users[0].username,
        "nvroneapp"
    );
    assert_eq!(query("SELECT id FROM nvrone.samples;"), "1\n");
    println!("REBUILD_DATABASE_OK");
    let mut cached = site.clone();
    cached.varnish.enabled = true;
    backend.write_varnish_config(&cached).unwrap();
    backend.write_varnish_config(&site).unwrap();
    println!("VARNISH_OK");
    let vhost = fs::read_to_string("/etc/nginx/sites-enabled/roundtrip.test.conf").unwrap();
    assert!(backend
        .write_vhost_and_reload(&site.domain, "invalid_test_directive;")
        .is_err());
    assert_eq!(
        fs::read_to_string("/etc/nginx/sites-enabled/roundtrip.test.conf").unwrap(),
        vhost
    );
    println!("NGINX_ROLLBACK_OK");
    let job = nuvra_core::CronJob {
        id: "test".into(),
        site_id: site.id.clone(),
        command: "true".into(),
        schedule: "0 3 * * *".into(),
        enabled: true,
        created_at: String::new(),
    };
    backend.sync_crons(&site, &[job]).unwrap();
    let installed = Command::new("crontab")
        .args(["-u", "nvrtest", "-l"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&installed.stdout).contains("0 3 * * * true"));
    backend.sync_crons(&site, &[]).unwrap();
    println!("CRON_OK");

    // Exercise the remote TCP code path using a dedicated account in the fixture.
    let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let remote_db = Db::open(&temp.join("remote.db")).unwrap();
    let password = uuid::Uuid::new_v4().simple().to_string();
    query(&format!(
        "CREATE USER 'nvrfixture'@'localhost' IDENTIFIED BY '{password}';
        GRANT ALL PRIVILEGES ON nvrremote.* TO 'nvrfixture'@'localhost' WITH GRANT OPTION;"
    ));
    let remote = remote_db
        .add_db_server(
            "VM TCP",
            "MariaDB",
            "127.0.0.1",
            3306,
            "nvrfixture",
            &password,
        )
        .unwrap();
    let client = LinuxSystemBackend::new(temp.clone()).with_directory(Arc::new(remote_db.clone()));
    let scoped = client.on_database_server(&remote.id).unwrap();
    scoped.create_db_and_user("nvrremote", None, None).unwrap();
    remote_db.insert_site(&site).unwrap();
    remote_db
        .create_database(
            &site.id,
            Some(&remote.id),
            "nvrremote",
            "utf8mb4",
            None,
            None,
        )
        .unwrap();
    assert!(remote_db.delete_db_server(&remote.id).is_err());
    assert_eq!(
        client.remote_db_address("nvrremote").unwrap().unwrap(),
        "127.0.0.1:3306"
    );
    let dump = temp.join("sample.sql");
    fs::write(
        &dump,
        "CREATE TABLE fixture (id int); INSERT INTO fixture VALUES (17);",
    )
    .unwrap();
    client.load_dump("nvrremote", &dump).unwrap();
    assert_eq!(query("SELECT id FROM nvrremote.fixture;"), "17\n");
    client
        .export_db("nvrremote", &temp.join("out.sql"))
        .unwrap();
    client.drop_db("nvrremote").unwrap();
    query("DROP USER 'nvrfixture'@'localhost';");
    println!("SQL_TCP_OK");

    let key = temp.join("key.pem");
    let chain = temp.join("cert.pem");
    assert!(Command::new("openssl")
        .args([
            "req",
            "-new",
            "-x509",
            "-nodes",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-subj",
            "/CN=roundtrip.test",
            "-days",
            "3",
            "-keyout"
        ])
        .arg(&key)
        .arg("-out")
        .arg(&chain)
        .status()
        .unwrap()
        .success());
    let mut cert = nuvra_core::SslCertificate {
        id: "fixture".into(),
        site_id: site.id.clone(),
        issuer: "Fixture".into(),
        valid_from: String::new(),
        valid_until: String::new(),
        sans: vec![site.domain.clone()],
        is_letsencrypt: false,
        cert_pem: fs::read_to_string(chain).unwrap(),
        key_pem: fs::read_to_string(key).unwrap(),
        chain_pem: None,
        created_at: String::new(),
    };
    backend.activate_certificate(&site, &mut cert).unwrap();
    let validity = chrono::DateTime::parse_from_rfc3339(&cert.valid_until).unwrap()
        - chrono::DateTime::parse_from_rfc3339(&cert.valid_from).unwrap();
    assert_eq!(validity.num_days(), 3);
    let live = Path::new("/etc/letsencrypt/live/roundtrip.test");
    fs::create_dir_all(live).unwrap();
    fs::write(live.join("fullchain.pem"), &cert.cert_pem).unwrap();
    fs::write(live.join("privkey.pem"), &cert.key_pem).unwrap();
    cert.is_letsencrypt = true;
    backend.activate_certificate(&site, &mut cert).unwrap();
    assert!(Command::new("openssl")
        .args([
            "req",
            "-new",
            "-x509",
            "-nodes",
            "-newkey",
            "ec",
            "-pkeyopt",
            "ec_paramgen_curve:prime256v1",
            "-subj",
            "/CN=roundtrip.test",
            "-days",
            "5",
            "-keyout"
        ])
        .arg(live.join("privkey.pem"))
        .arg("-out")
        .arg(live.join("fullchain.pem"))
        .status()
        .unwrap()
        .success());
    assert!(Command::new("systemctl")
        .args(["reload", "nginx"])
        .status()
        .unwrap()
        .success());
    backend.refresh_certificate_dates(&site, &mut cert).unwrap();
    let renewed = chrono::DateTime::parse_from_rfc3339(&cert.valid_until).unwrap()
        - chrono::DateTime::parse_from_rfc3339(&cert.valid_from).unwrap();
    assert_eq!(renewed.num_days(), 5);
    backend
        .write_vhost_and_reload(&site.domain, &vhost)
        .unwrap();
    println!("CERTIFICATE_OK");
}
