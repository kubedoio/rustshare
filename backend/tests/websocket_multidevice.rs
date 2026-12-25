mod support;
mod ws_test_common;

use support::calendar_harness::SERIAL;
use ws_test_common::{connect_websocket, receive_event, setup_test_server, upload_test_file};

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL and S3-compatible object storage"]
async fn test_broadcast_to_all_sessions() {
    let _serial = SERIAL.lock().await;
    let server = setup_test_server().await;
    let mut socket1 = connect_websocket(&server).await;
    let mut socket2 = connect_websocket(&server).await;
    let mut socket3 = connect_websocket(&server).await;

    let file = upload_test_file(&server, "test.txt").await;
    let event1 = receive_event(&mut socket1).await;
    let event2 = receive_event(&mut socket2).await;
    let event3 = receive_event(&mut socket3).await;

    for event in [&event1, &event2, &event3] {
        assert_eq!(event["type"], "Event");
        assert_eq!(event["event_type"], "FileUploaded");
        assert_eq!(event["aggregate_id"], file.id.to_string());
        assert!(event["event_id"].is_string());
    }
    assert_eq!(event1["event_id"], event2["event_id"]);
    assert_eq!(event2["event_id"], event3["event_id"]);

    socket1.close(None).await.expect("close first device");
    socket2.close(None).await.expect("close second device");
    socket3.close(None).await.expect("close third device");
}
