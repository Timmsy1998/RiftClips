use super::*;
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::AtomicU64,
};

pub const SIZE: u64 = 2_497_280_256;
const HASH: &str = "7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5";
const URL: &str = "https://huggingface.co/Qwen/Qwen3-4B-GGUF/resolve/bc640142c66e1fdd12af0bd68f40445458f3869b/Qwen3-4B-Q4_K_M.gguf";
pub fn path() -> PathBuf {
    config::data().join("Qwen3-4B-Q4_K_M.gguf")
}
pub fn runtime() -> Option<PathBuf> {
    let exe = std::env::current_exe()
        .ok()?
        .parent()?
        .join("llama")
        .join("llama-completion.exe");
    exe.is_file().then_some(exe)
}
fn allowed(host: &str) -> bool {
    host == "huggingface.co" || host.ends_with(".huggingface.co") || host.ends_with(".hf.co")
}
pub fn download(stop: &impl Fn() -> bool, progress: &AtomicU64) -> Result<()> {
    interruptible(stop, async {
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .timeout(Duration::from_secs(3600))
            .redirect(reqwest::redirect::Policy::custom(|a| {
                if a.previous().len() < 6
                    && a.url().scheme() == "https"
                    && a.url().host_str().is_some_and(allowed)
                {
                    a.follow()
                } else {
                    a.stop()
                }
            }))
            .build()?;
        let mut out = tempfile::NamedTempFile::new_in(config::data())?;
        let mut res = client.get(URL).send().await?;
        ensure!(res.status() == 200 && res.content_length().is_none_or(|n| n == SIZE));
        let mut hash = Sha256::new();
        let mut total = 0;
        while let Some(block) = res.chunk().await? {
            total += block.len() as u64;
            ensure!(total <= SIZE && !stop());
            hash.update(&block);
            out.write_all(&block)?;
            progress.store(total, Ordering::Relaxed);
        }
        ensure!(total == SIZE && format!("{:x}", hash.finalize()) == HASH && !stop());
        out.as_file().sync_all()?;
        out.persist_noclobber(path())?;
        Ok(())
    })
}

fn verified(stop: &impl Fn() -> bool) -> Result<fs::File> {
    let mut f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path())?;
    ensure!(f.metadata()?.len() == SIZE);
    let mut hash = Sha256::new();
    let mut buf = vec![0; 256 * 1024];
    loop {
        ensure!(!stop());
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n])
    }
    ensure!(format!("{:x}", hash.finalize()) == HASH);
    Ok(f)
}
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub evidence: usize,
    pub action: usize,
}
fn validate(bytes: &[u8], count: usize) -> Option<Choice> {
    // llama-completion b13918 appends a fixed EOF marker outside the grammar.
    let text = std::str::from_utf8(bytes).ok()?.trim_end();
    let c: Choice =
        serde_json::from_str(text.strip_suffix(" [end of text]").unwrap_or(text)).ok()?;
    (c.evidence < count && c.action < 2).then_some(c)
}
pub fn choose(
    review: &analysis::Review,
    role: &str,
    patch: Option<&str>,
    notes: Option<&knowledge::Snapshot>,
    vulkan: bool,
    stop: &impl Fn() -> bool,
) -> Result<Choice> {
    let exe = runtime().context("runtime")?;
    ensure!(ROLES.contains(&role) && !review.findings.is_empty() && !stop());
    let _lock = verified(stop)?;
    let mut prompt = format!(
        "<|im_start|>user\n/no_think\nChoose one high-impact actionable decision and the most useful supported trade-off and drill for this {role} player. Patch {patch:?}. Reward clear evidence and recurrence. Outcomes do not imply causation. Return JSON evidence and action indices only.\n"
    );
    if let Some(notes) = notes {
        let topics = notes.patch_topics();
        if !topics.is_empty() {
            prompt += &format!(
                "Official champion patch notes mention {}. Prefer replay verification for related trade-offs. Direction and magnitude unknown.\n",
                topics.join(", ")
            );
        }
    }
    let mut alternatives = vec![];
    for (i, f) in review.findings.iter().enumerate() {
        prompt += &format!(
            "Evidence {i}: {}. {} {}\n",
            f.topic.title(),
            f.fact,
            f.context
        );
        for (j, (trade, goal)) in f.topic.options().iter().enumerate() {
            prompt += &format!("Action {j}: {trade} {goal}\n");
            let json = format!(r#"{{"evidence":{i},"action":{j}}}"#);
            alternatives.push(serde_json::to_string(&json)?);
        }
    }
    prompt += "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n";
    let mut output = tempfile::tempfile()?;
    ensure!(!stop());
    let mut child = Command::new(&exe)
        .current_dir(exe.parent().context("runtime")?)
        .args([
            "--offline",
            "--color",
            "off",
            "--no-display-prompt",
            "--no-conversation",
            "-t",
            "2",
            "-c",
            "2048",
            "-n",
            "32",
            "-ngl",
            if vulkan { "99" } else { "0" },
            "--temp",
            "0",
            "--grammar",
        ])
        .arg(format!("root ::= {}", alternatives.join(" | ")))
        .arg("-m")
        .arg(path())
        .arg("-p")
        .arg(prompt)
        .env_clear()
        .envs(std::env::vars_os().filter(|(k, _)| {
            matches!(
                k.to_str().unwrap_or("").to_ascii_lowercase().as_str(),
                "systemroot" | "windir" | "temp" | "tmp" | "localappdata" | "userprofile"
            )
        }))
        .creation_flags(0x08000000 | 0x00004000)
        .stdin(Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                ensure!(status.success() && !stop());
                break;
            }
            Ok(None) if !stop() && start.elapsed() < Duration::from_secs(90) => {
                std::thread::sleep(Duration::from_millis(100))
            }
            _ => {
                let _ = child.kill();
                child.wait()?;
                anyhow::bail!("interrupted")
            }
        }
    }
    output.rewind()?;
    let mut bytes = vec![];
    output.take(1025).read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= 1024);
    validate(&bytes, review.findings.len()).context("unsupported response")
}
#[test]
fn closed_vocabulary() {
    assert!(
        allowed("cas-bridge.xethub.hf.co")
            && !allowed("bad-hf.co")
            && !allowed("huggingface.co.example.com")
    );
    assert!(validate(br#"{"evidence":0,"action":1}"#, 1).is_some());
    assert!(
        validate(
            br#"{"evidence":0,"action":1} [end of text]
"#,
            1
        )
        .is_some()
    );
    for b in [
        r#"{"evidence":0,"action":1} [end of text] more"#,
        r#"{"evidence":1,"action":0}"#,
        r#"{"evidence":0,"action":2}"#,
        r#"{"evidence":0,"action":0,"claim":"won"}"#,
    ] {
        assert!(validate(b.as_bytes(), 1).is_none())
    }
}
