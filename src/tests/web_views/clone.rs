use super::*;

fn send(host: &MockHost, mut msg: Value) {
    msg["window"] = json!([7, 8, 9, 10]);
    Codeup
        .handle(
            "cloneSources/codeup",
            ViewEvent::Message(msg.to_string()),
            &host.invocation(),
        )
        .unwrap();
}

fn reply(host: &MockHost, id: u32) -> Value {
    finish_reads(host);
    let reply = host
        .view_messages()
        .iter()
        .filter(|(key, _)| key == "cloneSources/codeup")
        .map(|(_, s)| serde_json::from_str::<Value>(s).unwrap())
        .find(|v| v["id"] == id)
        .unwrap();
    assert_eq!(reply["window"], json!([7, 8, 9, 10]));
    reply
}

fn source() -> MockHost {
    MockHost::install().with_capabilities(&["secrets", "net:openapi-rdc.aliyuncs.com", "storage"])
}

#[test]
fn clone_without_project_lists_organizations_and_searches_only_the_selected_one() {
    let host = source();
    send(&host, json!({"action":"status","id":1}));
    assert_eq!(reply(&host, 1)["data"]["signedIn"], false);
    assert!(host.requests().is_empty());
    host.set_secret("token", "test-only");
    host.set_setting("organization", r#""second""#);
    host.on_fetch(|r| {
        assert_eq!(r.method, "GET");
        assert!(r.body.is_none());
        let path = r.url.strip_prefix("https://openapi-rdc.aliyuncs.com/oapi/v1/").unwrap();
        let data = match path {
            "platform/organizations" => json!([{"id":"first","name":"A"},{"id":"second","name":"B"}]),
            "codeup/organizations/second/repositories?page=2&perPage=20&orderBy=last_activity_at&sort=desc&search=cart%20%26%20%2B" =>
                json!([{"pathWithNamespace":"second/team/cart","archived":true,"webUrl":"https://elsewhere.invalid/"}]),
            _ => panic!("unexpected path {path}"),
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("X-Total".into(), "21".into())],
            body: data.to_string().into_bytes(),
        })
    });
    send(&host, json!({"action":"organizations","id":2}));
    let data = reply(&host, 2);
    assert_eq!(data["data"][0]["id"], "first");
    assert_eq!(data["data"][1]["id"], "second");
    send(
        &host,
        json!({"action":"repositories","id":3,"org":"second","page":2,"query":" cart & + "}),
    );
    let page = reply(&host, 3);
    assert_eq!(
        page["data"],
        json!({"rows":[{"path":"second/team/cart","archived":true,
        "ssh":"git@codeup.aliyun.com:second/team/cart.git","https":"https://codeup.aliyun.com/second/team/cart.git"}],
        "total":21,"more":false})
    );
    assert_eq!(host.requests().len(), 2);
}

#[test]
fn clone_replaces_stale_requests_and_rejects_untrusted_paths() {
    let host = source();
    host.set_secret("token", "test-only");
    host.on_fetch(|r| {
        let path = if r.url.ends_with("search=bad") {
            "demo/../bad"
        } else {
            "demo/good"
        };
        Ok(HttpResponse {
            status: 200,
            headers: vec![("x-next-page".into(), "2".into())],
            body: json!([{"pathWithNamespace":path,"archived":false}])
                .to_string()
                .into_bytes(),
        })
    });
    let search = |id: u32, org: &str, q: &str| {
        send(
            &host,
            json!({"action":"repositories","id":id,"org":org,"page":1,"query":q}),
        )
    };
    search(1, "../org", "old");
    assert!(reply(&host, 1)["error"].is_string());
    assert!(host.requests().is_empty());
    search(2, "demo", "bad");
    assert!(reply(&host, 2)["error"].is_string());
    search(3, "demo", "old");
    search(4, "demo", "new");
    assert!(reply(&host, 3)["error"].is_string());
    assert_eq!(reply(&host, 4)["data"]["more"], true);
    search(5, "demo", "late");
    send(&host, json!({"action":"release","id":0}));
    finish_reads(&host);
    assert_eq!(host.view_messages().len(), 4);
}
