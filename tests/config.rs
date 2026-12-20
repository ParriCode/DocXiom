use docxiom::config::DocxiomConfig;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{fs, io, path::PathBuf, process::Command};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Keep each test isolated without changing the process working directory.
struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "docxiom-config-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn config_path(&self) -> PathBuf {
        self.0.join(".docxiom/config.toml")
    }

    fn load(&self, contents: &str) -> io::Result<DocxiomConfig> {
        let path = self.config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        DocxiomConfig::load_config(path)
    }

    fn repository(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        assert!(
            Command::new("git")
                .args(["init", "--quiet"])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        fs::canonicalize(path).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn missing_file_creates_empty_configuration() {
    let fixture = Fixture::new();
    let config = DocxiomConfig::load_config(fixture.config_path()).unwrap();
    assert!(fixture.config_path().is_file());
    assert!(config.git_repositories.is_empty());
    assert!(config.git_knowledge_database.is_none());
}

#[test]
fn loading_separates_knowledge_base_and_round_trips() {
    let fixture = Fixture::new();
    let config = fixture.load("[[repositories]]\nname = 'code'\npath = '/code'\n\n[[repositories]]\nname = 'vault'\npath = '/vault'\nknowledge_base = true\n").unwrap();
    assert_eq!(config.git_repositories.len(), 1);
    assert_eq!(config.git_repositories[0].path, PathBuf::from("/code"));
    assert_eq!(config.git_knowledge_database, Some(PathBuf::from("/vault")));
    config.save().unwrap();
    let reloaded = DocxiomConfig::load_config(fixture.config_path()).unwrap();
    assert_eq!(reloaded.git_repositories, config.git_repositories);
    assert_eq!(
        reloaded.git_knowledge_database,
        config.git_knowledge_database
    );
}

#[test]
fn malformed_toml_and_wrong_types_explain_failure() {
    let fixture = Fixture::new();
    for contents in ["repositories = [", "repositories = 42"] {
        let error = fixture.load(contents).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(error.to_string().contains("invalid TOML"));
        assert!(
            error
                .to_string()
                .contains(&fixture.config_path().display().to_string())
        );
    }
}

#[test]
fn read_failure_includes_operation_and_path() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.config_path()).unwrap();
    let error = DocxiomConfig::load_config(fixture.config_path()).unwrap_err();
    assert!(error.to_string().contains("read configuration file"));
    assert!(
        error
            .to_string()
            .contains(&fixture.config_path().display().to_string())
    );
}

#[test]
fn add_set_duplicate_and_switch_preserve_separation() {
    let fixture = Fixture::new();
    let first = fixture.repository("first");
    let second = fixture.repository("second");
    let mut config = fixture.load("").unwrap();
    config.add_repository(&first).unwrap();
    assert_eq!(
        config.add_repository(&first).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert!(config.set_database(&first).unwrap());
    assert!(config.git_repositories.is_empty());
    assert!(config.add_repository(&first).is_err());
    // A blocked temporary file proves repeated selection does not save.
    let temporary = fixture.config_path().with_extension("toml.tmp");
    fs::write(&temporary, "occupied").unwrap();
    assert!(!config.set_database(&first).unwrap());
    fs::remove_file(temporary).unwrap();
    config.add_repository(&second).unwrap();
    assert!(config.set_database(&second).unwrap());
    let loaded = DocxiomConfig::load_config(fixture.config_path()).unwrap();
    assert_eq!(loaded.git_knowledge_database, Some(second));
    assert_eq!(loaded.git_repositories.len(), 1);
    assert_eq!(loaded.git_repositories[0].path, first);
}

#[test]
fn failed_save_restores_memory_and_preserves_disk() {
    let fixture = Fixture::new();
    let repository = fixture.repository("code");
    let mut config = fixture.load("").unwrap();
    let before = fs::read(fixture.config_path()).unwrap();
    fs::write(fixture.config_path().with_extension("toml.tmp"), "occupied").unwrap();
    assert!(config.set_database(repository).is_err());
    assert!(config.git_repositories.is_empty());
    assert!(config.git_knowledge_database.is_none());
    assert_eq!(fs::read(fixture.config_path()).unwrap(), before);
}
