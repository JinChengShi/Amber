fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "刀郎".into());
    let client = reqwest::blocking::Client::builder()
        .user_agent(amber_core::artists::USER_AGENT)
        .timeout(std::time::Duration::from_secs(6))
        .build()
        .unwrap();
    let resp = client
        .get("https://music.163.com/api/search/get/web")
        .header("Referer", "https://music.163.com/")
        .header("Cookie", "appver=2.0.2")
        .query(&[("s", name.as_str()), ("type", "100"), ("offset", "0"), ("limit", "8"), ("total", "false")])
        .send();
    match resp {
        Ok(r) => {
            let status = r.status();
            let text = r.text().unwrap_or_default();
            println!("status={status} len={} body={}", text.len(), &text.chars().take(400).collect::<String>());
        }
        Err(e) => println!("request error: {e:?}"),
    }
    match amber_core::artists::fetch_artist_photo(&name) {
        amber_core::artists::LookupOutcome::Found(p) => {
            println!("fetched: matched={} source={} bytes={}", p.matched_name, p.source, p.bytes.len())
        }
        amber_core::artists::LookupOutcome::NotFound => println!("fetched: NotFound"),
        amber_core::artists::LookupOutcome::Transient(m) => println!("fetched: Transient({m})"),
    }
}
