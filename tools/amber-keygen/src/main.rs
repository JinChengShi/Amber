//! Seller-side CLI for Amber license keys.
//!
//! The signing seed is generated once and kept OUTSIDE the repository (default:
//! `~/.amber-license/seller.key`). Only the public key is compiled into the app, so the seed
//! never ships to buyers. Back it up: losing it means you can no longer issue keys that the
//! released app accepts, and leaking it means anyone can.
//!
//! ```text
//! amber-keygen init                 # create the seller key pair (once), print the public key
//! amber-keygen issue                # perpetual, not device-bound
//! amber-keygen issue --days 365     # annual
//! amber-keygen issue --machine AB12C-DE34F --ref tb-123456
//! amber-keygen batch --count 100    # 100 cards for auto-delivery (one key per line)
//! amber-keygen inspect AMBER-...    # decode a key and check its signature
//! amber-keygen pubkey               # print the embedded public key of the current seed
//! ```

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use amber_core::license::{self, LicensePayload};
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{Ed25519KeyPair, KeyPair};

const HELP: &str = "\
Amber 激活码签发工具（卖家自用，请勿分发给买家）

用法：
  amber-keygen init [--force] [--keyfile <path>]
      生成卖家签名私钥（默认 %USERPROFILE%\\.amber-license\\seller.key，可用环境变量
      AMBER_SELLER_KEY 覆盖）。--force 会覆盖已有私钥：旧私钥签发的激活码将无法在新版本中校验。
  amber-keygen issue [--forever | --days <N>] [--machine <XXXXX-XXXXX>] [--ref <备注>] [--keyfile <path>]
      签发一条激活码。默认永久授权、不绑定设备。
        --days N         有效期 N 天（自签发起）
        --forever        永久有效（默认）
        --machine CODE   绑定买家在「设置 → 授权激活」里看到的机器码
        --ref TEXT       备注/订单号（最多 16 字节，写入激活码，仅用于核对）
  amber-keygen inspect <激活码>
      解析激活码、显示内容并校验签名（不会修改任何东西）。
  amber-keygen batch --count <N> [--out <卡密文件>] [--ledger <台账CSV>] [--prefix <前缀>] [--start <起始序号>]
                     [--forever | --days <N>] [--keyfile <path>]
      批量生成不绑定设备的激活码，用于淘宝自动发货：
        --count N        生成数量（1–9999）
        --out FILE       卡密文件，一行一条激活码（默认 amber-cards-<日期>-<序号>.txt）
        --ledger FILE    台账 CSV（默认与 --out 同名的 .ledger.csv），记录备注、激活码、签发日期
        --prefix TEXT    备注前缀（默认 tb，最多 2 个 ASCII 字符；备注形如 tb-20261230-0001，共 16 字节）
        --start N        起始序号（默认 1；同一天补卡时用，避免备注重复）
        --days N         有效期 N 天（默认永久）
  amber-keygen pubkey [--keyfile <path>]
      打印当前私钥对应的公钥（用于写入 crates/amber-core/src/license.rs 的 LICENSE_PUBKEY）。
";

fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode_32(text: &str) -> Result<[u8; 32], String> {
    let clean: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = clean.as_bytes();
    if bytes.len() != 64 {
        return Err(format!("seed 应为 64 个十六进制字符（当前 {} 个）", bytes.len()));
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        let hi = hex_val(bytes[i * 2])?;
        let lo = hex_val(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

fn hex_val(c: u8) -> Result<u8, String> {
    match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err("seed 包含非十六进制字符".into()),
    }
}

fn default_key_path() -> PathBuf {
    if let Some(p) = std::env::var_os("AMBER_SELLER_KEY") {
        if !p.is_empty() {
            return PathBuf::from(p);
        }
    }
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".amber-license").join("seller.key")
}

fn next_arg(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    if *i + 1 >= args.len() {
        return Err(format!("{flag} 缺少参数值"));
    }
    *i += 1;
    Ok(args[*i].clone())
}

fn parse_keyfile(args: &[String]) -> Result<Option<PathBuf>, String> {
    let mut i = 0;
    let mut out = None;
    while i < args.len() {
        if args[i] == "--keyfile" {
            out = Some(PathBuf::from(next_arg(args, &mut i, "--keyfile")?));
        }
        i += 1;
    }
    Ok(out)
}

fn load_seed(path: &Path) -> Result<[u8; 32], String> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        format!(
            "无法读取卖家私钥 {}：{e}\n请先运行 `amber-keygen init` 生成密钥。",
            path.display()
        )
    })?;
    for line in text.lines() {
        let line = line.trim();
        if let Some(seed) = line.strip_prefix("seed=") {
            return hex_decode_32(seed);
        }
    }
    Err(format!("{} 里没有找到 seed= 行，请确认文件没有损坏", path.display()))
}

fn keypair_for(seed: &[u8; 32]) -> Result<Ed25519KeyPair, String> {
    Ed25519KeyPair::from_seed_unchecked(seed).map_err(|_| "私钥格式无效".to_string())
}

fn public_key_bytes(kp: &Ed25519KeyPair) -> [u8; 32] {
    let mut pk = [0u8; 32];
    pk.copy_from_slice(kp.public_key().as_ref());
    pk
}

fn rust_pubkey_snippet(pk: &[u8; 32]) -> String {
    let rows: Vec<String> = pk
        .chunks(8)
        .map(|chunk| format!("    {}", chunk.iter().map(|b| format!("0x{b:02x}")).collect::<Vec<_>>().join(", ")))
        .collect();
    format!("pub const LICENSE_PUBKEY: [u8; 32] = [\n{},\n];", rows.join(",\n"))
}

fn cmd_init(args: &[String]) -> Result<(), String> {
    let force = args.iter().any(|a| a == "--force");
    let path = parse_keyfile(args)?.unwrap_or_else(default_key_path);
    if path.exists() && !force {
        return Err(format!(
            "卖家私钥已存在：{}\n如需重新生成请加 --force。注意：重新生成后，旧私钥签发的激活码在新版本里全部失效，\n并且必须把新公钥写入 crates/amber-core/src/license.rs 重新编译发布。",
            path.display()
        ));
    }
    let rng = SystemRandom::new();
    let mut seed = [0u8; 32];
    rng.fill(&mut seed).map_err(|_| "无法获取系统随机数".to_string())?;
    let kp = keypair_for(&seed)?;
    let pk = public_key_bytes(&kp);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("无法创建目录 {}：{e}", parent.display()))?;
    }
    let body = format!(
        "# Amber license signing key (Ed25519 seed). KEEP SECRET, BACK UP.\n# Anyone with this file can issue valid activation keys.\nseed={}\n",
        hex_encode(&seed)
    );
    std::fs::write(&path, body).map_err(|e| format!("无法写入 {}：{e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }

    println!("已生成卖家签名私钥：{}", path.display());
    println!("请立即备份该文件并妥善保密——任何拿到它的人都能签发激活码；不要提交到仓库或发给买家。\n");
    println!("当前内嵌公钥（与 license.rs 里的一致才说明应用能校验你的激活码）：");
    println!("{}", rust_pubkey_snippet(&pk));
    println!("公钥十六进制：{}", hex_encode(&pk));
    println!("\n如果这是新生成的密钥，请把上面的 `pub const LICENSE_PUBKEY` 覆盖写入");
    println!("crates/amber-core/src/license.rs，然后重新构建安装包。");
    Ok(())
}

fn cmd_pubkey(args: &[String]) -> Result<(), String> {
    let path = parse_keyfile(args)?.unwrap_or_else(default_key_path);
    let seed = load_seed(&path)?;
    let pk = public_key_bytes(&keypair_for(&seed)?);
    println!("私钥文件：{}", path.display());
    println!("{}", rust_pubkey_snippet(&pk));
    println!("公钥十六进制：{}", hex_encode(&pk));
    Ok(())
}

/// Signs one key with the seller key and self-checks it with the derived public key (catches
/// typos in the encoder before a buyer ever sees the key).
fn sign_key(
    kp: &Ed25519KeyPair,
    plan: &str,
    now: i64,
    days: Option<i64>,
    machine: &str,
    reference: &str,
) -> Result<(String, LicensePayload), String> {
    let expires_at = match days {
        Some(n) => now + n * 86_400,
        None => 0,
    };
    let payload = LicensePayload {
        version: 1,
        plan: plan.to_string(),
        issued_at: now,
        expires_at,
        machine: machine.to_string(),
        reference: reference.trim().to_string(),
    };
    let payload_bytes = license::encode_payload(&payload)?;
    let msg = license::signing_message(&payload_bytes);
    let sig_vec = kp.sign(&msg);
    let mut sig = [0u8; license::SIG_LEN];
    sig.copy_from_slice(sig_vec.as_ref());
    let key = license::encode_key(&payload_bytes, &sig);
    let pk = public_key_bytes(kp);
    let decoded = license::verify_key_with(&pk, &key, machine, now)
        .map_err(|e| format!("内部自检失败（请把此信息反馈给开发者）：{e}"))?;
    Ok((key, decoded))
}

fn cmd_issue(args: &[String]) -> Result<(), String> {
    let mut days: Option<i64> = None;
    let mut forever = false;
    let mut machine_raw = String::new();
    let mut reference = String::new();
    let mut keyfile: Option<PathBuf> = None;
    let mut plan = license::PLAN_STD.to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--days" => {
                let v = next_arg(args, &mut i, "--days")?;
                let n: i64 = v.parse().map_err(|_| format!("--days 需要整数天数，收到：{v}"))?;
                days = Some(n);
            }
            "--forever" => forever = true,
            "--machine" => machine_raw = next_arg(args, &mut i, "--machine")?,
            "--ref" => reference = next_arg(args, &mut i, "--ref")?,
            "--plan" => plan = next_arg(args, &mut i, "--plan")?,
            "--keyfile" => keyfile = Some(PathBuf::from(next_arg(args, &mut i, "--keyfile")?)),
            other => return Err(format!("未知参数：{other}（运行 amber-keygen --help 查看用法）")),
        }
        i += 1;
    }
    if forever && days.is_some() {
        return Err("--forever 与 --days 只能二选一".into());
    }
    if let Some(n) = days {
        if n <= 0 {
            return Err("--days 必须大于 0；永久授权请用 --forever 或省略该参数".into());
        }
    }

    let machine = if machine_raw.trim().is_empty() {
        String::new()
    } else {
        let norm = license::normalize_machine_code(&machine_raw)
            .ok_or_else(|| format!("机器码格式不正确：{machine_raw}（应为 10 位十六进制，如 AB12C-DE34F）"))?;
        if norm.chars().filter(|c| *c != '-').all(|c| c == '0') {
            return Err("机器码不能全为 0，请让买家重新复制".into());
        }
        norm
    };

    let path = keyfile.unwrap_or_else(default_key_path);
    let seed = load_seed(&path)?;
    let kp = keypair_for(&seed)?;

    let now = now_secs();
    let (key, payload) = sign_key(&kp, &plan, now, days, &machine, &reference)?;

    // `sign_key` already verified the fresh key; here we only warn when a reference was cut.
    let effective_ref = payload.reference.clone();
    if !reference.trim().is_empty() && effective_ref != reference.trim() {
        eprintln!(
            "提示：备注超过 {} 字节，已截断为「{}」。",
            license::MAX_REF_BYTES,
            effective_ref
        );
    }

    println!("激活码（整段复制发给买家，共 {} 个字符）：\n", key.len());
    println!("{key}\n");
    println!("授权版本：{}（{}）", license::PLAN_LABEL, payload.plan);
    println!("签发日期：{}", license::format_date_cn(now));
    match days {
        Some(n) => println!(
            "有效期至：{}（{} 天，到期后专业功能需续期）",
            license::format_date_cn(payload.expires_at),
            n
        ),
        None => println!("有效期至：永久有效"),
    }
    println!(
        "绑定设备：{}",
        if machine.is_empty() {
            "不绑定（同一激活码可在多台电脑使用）".to_string()
        } else {
            format!("{machine}（仅这台电脑可用）")
        }
    );
    if !effective_ref.is_empty() {
        println!("备注：{}", effective_ref);
    }
    println!("私钥文件：{}", path.display());
    Ok(())
}

fn cmd_batch(args: &[String]) -> Result<(), String> {
    let mut count: Option<usize> = None;
    let mut out: Option<PathBuf> = None;
    let mut ledger: Option<PathBuf> = None;
    let mut prefix = "tb".to_string();
    let mut start: usize = 1;
    let mut days: Option<i64> = None;
    let mut keyfile: Option<PathBuf> = None;
    let mut plan = license::PLAN_STD.to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--count" => {
                let v = next_arg(args, &mut i, "--count")?;
                count = Some(v.parse().map_err(|_| format!("--count 需要正整数，收到：{v}"))?);
            }
            "--out" => out = Some(PathBuf::from(next_arg(args, &mut i, "--out")?)),
            "--ledger" => ledger = Some(PathBuf::from(next_arg(args, &mut i, "--ledger")?)),
            "--prefix" => prefix = next_arg(args, &mut i, "--prefix")?,
            "--start" => {
                let v = next_arg(args, &mut i, "--start")?;
                start = v.parse().map_err(|_| format!("--start 需要正整数，收到：{v}"))?;
            }
            "--days" => {
                let v = next_arg(args, &mut i, "--days")?;
                let n: i64 = v.parse().map_err(|_| format!("--days 需要整数天数，收到：{v}"))?;
                days = Some(n);
            }
            "--plan" => plan = next_arg(args, &mut i, "--plan")?,
            "--keyfile" => keyfile = Some(PathBuf::from(next_arg(args, &mut i, "--keyfile")?)),
            other => return Err(format!("未知参数：{other}（运行 amber-keygen --help 查看用法）")),
        }
        i += 1;
    }

    let count = count.ok_or("缺少 --count <数量>，例如：amber-keygen batch --count 100")?;
    if count == 0 || count > 9999 {
        return Err("--count 需在 1–9999 之间（备注序号占 4 位）".into());
    }
    if start == 0 || start + count - 1 > 9999 {
        return Err("--start 需大于 0，且 --start + --count - 1 不超过 9999".into());
    }
    let prefix = prefix.trim();
    if prefix.is_empty() || prefix.len() > 2 || !prefix.is_ascii() {
        return Err("--prefix 需为 1–2 个 ASCII 字符（默认 tb；备注总长 16 字节，格式 前缀-YYYYMMDD-序号）".into());
    }
    if let Some(n) = days {
        if n <= 0 {
            return Err("--days 必须大于 0；永久授权请省略该参数".into());
        }
    }

    let path = keyfile.unwrap_or_else(default_key_path);
    let seed = load_seed(&path)?;
    let kp = keypair_for(&seed)?;

    let now = now_secs();
    let date = license::format_date_cn(now).replace('-', "");
    let default_stem = format!("amber-cards-{date}-{start:04}");
    let out = out.unwrap_or_else(|| PathBuf::from(format!("{default_stem}.txt")));
    let ledger = ledger.unwrap_or_else(|| {
        let stem = out
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_stem.clone());
        let mut p = out.clone();
        p.set_file_name(format!("{stem}.ledger.csv"));
        p
    });
    if out.exists() {
        return Err(format!(
            "{} 已存在，为避免覆盖未售出的卡密，请换一个 --out（同一天补卡可用 --start 接续序号）",
            out.display()
        ));
    }
    if ledger == out {
        return Err("--ledger 不能与 --out 是同一个文件".into());
    }
    if ledger.exists() {
        return Err(format!("{} 已存在，请换一个 --ledger 或先备份旧台账", ledger.display()));
    }

    let mut cards = String::new();
    let mut csv = String::from("ref,key,plan,issued_at,issued_date,expires_at,note\n");
    let mut seen = std::collections::HashSet::with_capacity(count);
    for offset in 0..count {
        let seq = start + offset;
        let reference = format!("{prefix}-{date}-{seq:04}");
        let (key, decoded) = sign_key(&kp, &plan, now, days, "", &reference)?;
        if !seen.insert(key.clone()) {
            return Err("内部错误：生成了重复的激活码，请重试".into());
        }
        cards.push_str(&key);
        cards.push('\n');
        let expires = if decoded.expires_at == 0 {
            String::new()
        } else {
            license::format_date_cn(decoded.expires_at)
        };
        csv.push_str(&format!(
            "{},{},{},{},{},{},{}\n",
            reference,
            key,
            decoded.plan,
            decoded.issued_at,
            license::format_date_cn(decoded.issued_at),
            expires,
            "自动发货卡密"
        ));
    }

    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("无法创建目录 {}：{e}", parent.display()))?;
        }
    }
    std::fs::write(&out, &cards).map_err(|e| format!("无法写入 {}：{e}", out.display()))?;
    std::fs::write(&ledger, &csv).map_err(|e| format!("无法写入 {}：{e}", ledger.display()))?;

    println!("已生成 {count} 条不绑定设备的激活码（{}）", plan);
    println!("卡密文件（一行一条，直接粘贴/导入淘宝自动发货卡密库）：");
    println!("  {}", out.display());
    println!("台账 CSV（自己留存，按「备注」核对订单）：");
    println!("  {}", ledger.display());
    println!(
        "备注范围：{prefix}-{date}-{start:04} … {prefix}-{date}-{:04}",
        start + count - 1
    );
    match days {
        Some(n) => println!(
            "有效期：{} 天，至 {}（到期后专业功能需续期）",
            n,
            license::format_date_cn(now + n * 86_400)
        ),
        None => println!("有效期：永久有效"),
    }
    println!("私钥文件：{}", path.display());
    println!("提示：同一天再补卡请加 --start {next}（避免备注重复）。", next = start + count);
    Ok(())
}

fn cmd_inspect(args: &[String]) -> Result<(), String> {
    let key: String = args[1..].iter().map(|s| s.trim()).collect::<Vec<_>>().join("");
    if key.is_empty() {
        return Err("用法：amber-keygen inspect <激活码>".into());
    }
    let (payload_bytes, sig) = license::decode_key(&key)?;
    let payload = license::decode_payload(&payload_bytes)?;
    println!("类型：{}（{}）", license::PLAN_LABEL, payload.plan);
    println!("签发日期：{}", license::format_date_cn(payload.issued_at));
    let now = now_secs();
    if payload.expires_at == 0 {
        println!("有效期：永久有效");
    } else if payload.expires_at <= now {
        println!("有效期：{}（已过期）", license::format_date_cn(payload.expires_at));
    } else {
        let days_left = (payload.expires_at - now + 86_399) / 86_400;
        println!(
            "有效期：{}（剩余约 {} 天）",
            license::format_date_cn(payload.expires_at),
            days_left
        );
    }
    println!(
        "绑定设备：{}",
        if payload.machine.is_empty() {
            "不绑定".to_string()
        } else {
            payload.machine.clone()
        }
    );
    if !payload.reference.is_empty() {
        println!("备注：{}", payload.reference);
    }
    match license::verify_key(&key, &payload.machine, now) {
        Ok(_) => println!("签名校验：通过（当前应用内置公钥认可该激活码）"),
        Err(e) => println!("签名校验：未通过 —— {e}"),
    }
    let _ = sig;
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" || args[0] == "help" {
        print!("{HELP}");
        return;
    }
    let result = match args[0].as_str() {
        "init" => cmd_init(&args),
        "issue" => cmd_issue(&args),
        "batch" => cmd_batch(&args),
        "inspect" => cmd_inspect(&args),
        "pubkey" => cmd_pubkey(&args),
        other => Err(format!("未知子命令：{other}（运行 amber-keygen --help 查看用法）")),
    };
    if let Err(e) = result {
        eprintln!("错误：{e}");
        std::process::exit(1);
    }
}
