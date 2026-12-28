//! What a large new file costs, measured in a process of its own.

use super::*;

const CHECKOUT: &str = "COMPARISON_MEMORY_CHECKOUT";
const FILE_MIB: u64 = 96;

#[test]
fn a_large_new_file_is_not_held() {
    if let Ok(path) = std::env::var(CHECKOUT) {
        let compared = compare(&path, None, PRODUCTION).unwrap();
        assert_eq!(compared.comparison.entries.len(), 1);
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
        println!("peak {}", peak.unwrap().trim());
        return;
    }
    let checkout = Checkout::new();
    checkout.write("a.txt", "text\n");
    checkout.commit();
    let file = fs::File::create(checkout.full("disk.img")).unwrap();
    file.set_len(FILE_MIB * 1024 * 1024).unwrap();
    let test = std::env::current_exe().unwrap();
    let output = crate::child_process::windowless_command(test)
        .args(["a_large_new_file_is_not_held", "--nocapture"])
        .env(CHECKOUT, checkout.path())
        .output()
        .unwrap();
    let output = String::from_utf8_lossy(&output.stdout).into_owned();
    let peak = output
        .split_once("peak ")
        .and_then(|(_, peak)| peak.split_whitespace().next())
        .unwrap_or_else(|| panic!("{output}"));
    let peak = peak.parse::<u64>().unwrap() / 1024;
    assert!(peak < FILE_MIB / 2, "{peak} MiB");
}
