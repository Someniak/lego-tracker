//! Security regression tests: provider credentials never reach log output,
//! even when an outbound request fails at the transport layer.
use std::io;
use std::sync::{Arc, Mutex};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

use lego_tracker::integrations::Provider;
use lego_tracker::integrations::bricklink::BrickLinkApi;
use lego_tracker::integrations::brickowl::BrickOwlApi;
use lego_tracker::integrations::brickset::BricksetApi;
use lego_tracker::integrations::rebrickable::Rebrickable;

#[derive(Clone)]
struct SharedWriter(Arc<Mutex<Vec<u8>>>);

impl io::Write for SharedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedWriter {
    type Writer = SharedWriter;

    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn capture_warn_logs(run: impl FnOnce()) -> String {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let subscriber = tracing_subscriber::fmt()
        .with_writer(SharedWriter(buffer.clone()))
        .with_ansi(false)
        .with_env_filter(EnvFilter::new("warn"))
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = buffer
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    String::from_utf8(bytes).expect("logs are UTF-8")
}

fn assert_no_canary(logs: &str, canaries: &[&str]) {
    for canary in canaries {
        assert!(
            !logs.contains(canary),
            "log output leaked credential {canary:?}:\n{logs}"
        );
    }
}

#[test]
fn transport_failures_do_not_log_provider_keys_or_query_strings() {
    let brickset_key = "BRICKSET_CANARY_SECRET_7f3a";
    let brickowl_key = "BRICKOWL_CANARY_SECRET_9c2d";
    let rebrickable_key = "REBRICKABLE_CANARY_SECRET_1e4b";
    let bricklink_consumer_key = "BRICKLINK_CK_CANARY_5a6c";
    let bricklink_consumer_secret = "BRICKLINK_CS_CANARY_8d7e";
    let bricklink_token_value = "BRICKLINK_TV_CANARY_2b9f";
    let bricklink_token_secret = "BRICKLINK_TS_CANARY_4c1a";

    let logs = capture_warn_logs(|| {
        let brickset = BricksetApi::new(brickset_key, "http://127.0.0.1:1/api/v3.asmx").with_gap(0);
        assert!(brickset.fetch_set("10305").is_err());

        let brickowl = BrickOwlApi::new(brickowl_key, "http://127.0.0.1:1/v1").with_gap(0);
        assert!(brickowl.fetch_quote("10305-1", "Castle").is_err());

        let rebrickable =
            Rebrickable::new(rebrickable_key, "http://user:pass@127.0.0.1:1/api").with_gap(0);
        assert!(rebrickable.fetch_set("10305-1").is_err());

        let bricklink = BrickLinkApi::new(
            bricklink_consumer_key,
            bricklink_consumer_secret,
            bricklink_token_value,
            bricklink_token_secret,
            "http://127.0.0.1:1/api",
        )
        .with_gap(0);
        assert!(bricklink.fetch_quote("10305-1", "Castle").is_err());
    });

    assert!(logs.contains("Brickset API unreachable"), "{logs}");
    assert!(logs.contains("BrickOwl API unreachable"), "{logs}");
    assert!(logs.contains("Rebrickable unreachable"), "{logs}");
    assert!(logs.contains("BrickLink API unreachable"), "{logs}");
    assert!(logs.contains("127.0.0.1:1"), "{logs}");
    assert_no_canary(
        &logs,
        &[
            brickset_key,
            brickowl_key,
            rebrickable_key,
            bricklink_consumer_key,
            bricklink_consumer_secret,
            bricklink_token_value,
            bricklink_token_secret,
            "apiKey=",
            "key=",
            "user:pass",
        ],
    );
}

#[test]
fn invalid_header_credentials_do_not_echo_into_logs() {
    let rebrickable_key = "RB_BAD_HEADER_CANARY\r\nX-Injected: secret";
    let brickset_key = "BS_BAD_HEADER_CANARY\r\nX-Injected: secret";
    let logs = capture_warn_logs(|| {
        let rebrickable = Rebrickable::new(rebrickable_key, "http://127.0.0.1:1/api").with_gap(0);
        assert!(rebrickable.fetch_set("10305-1").is_err());

        let brickset = BricksetApi::new(brickset_key, "http://127.0.0.1:1/api/v3.asmx").with_gap(0);
        assert!(brickset.fetch_set("10305").is_err());
    });

    assert!(logs.contains("Rebrickable unreachable"), "{logs}");
    assert!(logs.contains("Brickset API unreachable"), "{logs}");
    assert_no_canary(
        &logs,
        &[
            "RB_BAD_HEADER_CANARY",
            "BS_BAD_HEADER_CANARY",
            "Authorization",
            "X-Injected",
        ],
    );
}
