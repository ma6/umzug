//! The guard that keeps integration tests on test data. Runs without the
//! test Nextcloud.

mod common;

use common::guard_nextcloud;

#[test]
fn the_local_test_nextcloud_is_allowed() {
    assert_eq!(guard_nextcloud("http://127.0.0.1:8081/remote.php/dav/files/lucja"), "a");
    assert_eq!(guard_nextcloud("http://127.0.0.1:8082/remote.php/dav/files/soeren"), "b");
    assert_eq!(guard_nextcloud("http://127.0.0.1:8083/remote.php/dav/files/lucja"), "a");
}

#[test]
fn any_other_server_is_refused() {
    for url in [
        "https://cloud.example.org/remote.php/dav/files/lucja",
        "http://localhost:8081/remote.php/dav/files/lucja",
        "http://127.0.0.1:8084/remote.php/dav/files/lucja",
        "http://127.0.0.1:80810/remote.php/dav/files/lucja",
        "http://127.0.0.1:8081@cloud.example.org/remote.php",
        "http://127.0.0.1:8081/x@cloud.example.org",
        "https://127.0.0.1:8081/remote.php/dav/files/lucja",
    ] {
        let refused = std::panic::catch_unwind(|| guard_nextcloud(url)).is_err();
        assert!(refused, "{url} should be refused");
    }
}

#[test]
#[should_panic(expected = "reads only entries of the test setup")]
fn test_secrets_come_only_from_the_test_setup() {
    common::test_secret("umzug_0123");
}
