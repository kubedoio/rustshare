mod support;
mod ws_test_common;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use support::calendar_harness::SERIAL;
use tokio_tungstenite::tungstenite::Message;
use ws_test_common::{connect_websocket, receive_event, setup_test_server, upload_test_file};

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL and S3-compatible object storage"]
async fn test_catchup_after_disconnect() {
    let _serial = SERIAL.lock().await;
    let server = setup_test_server().await;
    let mut socket = connect_websocket(&server).await;

    let first_file = upload_test_file(&server, "file1.txt").await;
    let first = receive_event(&mut socket).await;
    assert_eq!(first["type"], "Event");
    assert_eq!(first["event_type"], "FileUploaded");
    assert_eq!(first["aggregate_id"], first_file.id.to_string());
    let last_event_id = first["event_id"]
        .as_str()
        .expect("event_id string")
        .to_string();
    socket.close(None).await.expect("close first connection");

    let mut expected_file_ids = Vec::new();
    for i in 2..=6 {
        let file = upload_test_file(&server, &format!("file{i}.txt")).await;
        expected_file_ids.push(file.id.to_string());
    }

    let mut socket = connect_websocket(&server).await;
    let sync_request = json!({
        "type": "sync",
        "last_seen_event_id": last_event_id,
    });
    socket
        .send(Message::Text(sync_request.to_string().into()))
        .await
        .expect("send catch-up request");

    for expected_file_id in expected_file_ids {
        let event = receive_event(&mut socket).await;
        assert_eq!(event["type"], "Event");
        assert_eq!(event["event_type"], "FileUploaded");
        assert_eq!(event["aggregate_id"], expected_file_id);
        assert!(event["event_id"].is_string());
        assert_eq!(event["aggregate_type"], "file");
        assert!(event["timestamp"].is_string());
        assert!(event["version"].is_i64());
    }
    socket.close(None).await.expect("close catch-up connection");
}

#[tokio::test]
#[ignore = "Requires disposable PostgreSQL and S3-compatible object storage"]
async fn test_catchup_with_invalid_id() {
    let _serial = SERIAL.lock().await;
    let server = setup_test_server().await;
    let mut socket = connect_websocket(&server).await;

    let sync_request = json!({
        "type": "sync",
        "last_seen_event_id": "00000000-0000-0000-0000-000000000000",
    });
    socket
        .send(Message::Text(sync_request.to_string().into()))
        .await
        .expect("send invalid catch-up request");

    match tokio::time::timeout(std::time::Duration::from_millis(300), socket.next()).await {
        Err(_) => {}
        Ok(Some(Ok(Message::Text(text)))) => {
            let response: serde_json::Value =
                serde_json::from_str(&text).expect("parse catch-up response");
            assert_ne!(response["type"], "error");
        }
        Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
        Ok(Some(Ok(message))) => panic!("unexpected catch-up response: {message:?}"),
        Ok(Some(Err(error))) => panic!("invalid catch-up ID caused a socket error: {error}"),
        Ok(None) => panic!("invalid catch-up ID closed the connection"),
    }

    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        socket.send(Message::Close(None)),
    )
    .await
    .expect("connection did not remain open after invalid catch-up ID")
    .expect("send close on still-open connection");
}
