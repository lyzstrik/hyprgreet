use std::fs;
use std::path::Path;

const POWER_SUPPLY_DIR: &str = "/sys/class/power_supply";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryInfo {
    pub capacity: u8,
    pub charging: bool,
}

impl BatteryInfo {
    /// Nerd Font icon + percentage, e.g. `󰂄 84%` while charging, `󰂁 84%` otherwise.
    pub fn label(&self) -> String {
        // md-battery_outline, 10 .. 90, md-battery (full)
        const LEVELS: [char; 11] = [
            '\u{f008e}',
            '\u{f007a}',
            '\u{f007b}',
            '\u{f007c}',
            '\u{f007d}',
            '\u{f007e}',
            '\u{f007f}',
            '\u{f0080}',
            '\u{f0081}',
            '\u{f0082}',
            '\u{f0079}',
        ];
        let icon = if self.charging {
            '\u{f0084}'
        } else {
            LEVELS[usize::from(self.capacity / 10)]
        };
        format!("{icon} {}%", self.capacity)
    }
}

/// Reads the first `BAT*` power supply; `None` on desktops without a battery.
pub fn read_battery() -> Option<BatteryInfo> {
    read_battery_from(Path::new(POWER_SUPPLY_DIR))
}

fn read_battery_from(root: &Path) -> Option<BatteryInfo> {
    let mut bats: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("BAT"))
        })
        .collect();
    bats.sort();
    bats.iter().find_map(|dir| {
        let capacity = fs::read_to_string(dir.join("capacity")).ok()?;
        let status = fs::read_to_string(dir.join("status")).unwrap_or_default();
        parse_battery(&capacity, &status)
    })
}

fn parse_battery(capacity: &str, status: &str) -> Option<BatteryInfo> {
    let capacity = capacity.trim().parse::<u8>().ok()?.min(100);
    Some(BatteryInfo {
        capacity,
        charging: status.trim().eq_ignore_ascii_case("charging"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sysfs_values() {
        assert_eq!(
            parse_battery("84\n", "Charging\n"),
            Some(BatteryInfo {
                capacity: 84,
                charging: true
            })
        );
        let dis = parse_battery("84\n", "Discharging\n").unwrap();
        assert!(!dis.charging);
        assert!(!parse_battery("100", "Full").unwrap().charging);
        assert!(!parse_battery("80", "Not charging").unwrap().charging);
        assert_eq!(parse_battery("140", "Full").unwrap().capacity, 100);
        assert_eq!(parse_battery("", "Full"), None);
        assert_eq!(parse_battery("abc", "Charging"), None);
    }

    #[test]
    fn formats_icon_and_percentage() {
        let charging = BatteryInfo {
            capacity: 84,
            charging: true,
        };
        assert_eq!(charging.label(), "\u{f0084} 84%");
        let full = BatteryInfo {
            capacity: 100,
            charging: false,
        };
        assert_eq!(full.label(), "\u{f0079} 100%");
        let low = BatteryInfo {
            capacity: 4,
            charging: false,
        };
        assert_eq!(low.label(), "\u{f008e} 4%");
    }

    #[test]
    fn scans_bat_directories_and_skips_others() {
        let root = std::env::temp_dir().join(format!("hyprgreet-bat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("AC")).unwrap();
        fs::write(root.join("AC/online"), "1\n").unwrap();
        assert_eq!(read_battery_from(&root), None);

        fs::create_dir_all(root.join("BAT0")).unwrap();
        fs::write(root.join("BAT0/capacity"), "57\n").unwrap();
        fs::write(root.join("BAT0/status"), "Discharging\n").unwrap();
        assert_eq!(
            read_battery_from(&root),
            Some(BatteryInfo {
                capacity: 57,
                charging: false
            })
        );
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(read_battery_from(&root), None);
    }
}
