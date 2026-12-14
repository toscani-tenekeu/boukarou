//! The operating system catalogue.
use crate::db::get_setting;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Image {
    pub id: &'static str,
    pub family: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub alias: &'static str,
}

const fn img(id: &'static str, family: &'static str, name: &'static str, version: &'static str, alias: &'static str) -> Image {
    Image {
        id,
        family,
        name,
        version,
        alias,
    }
}

// The same catalogue as the hosted KmerHosting LXC platform.
pub static IMAGES: &[Image] = &[
    img("ubuntu-26.04", "ubuntu", "Ubuntu", "26.04 LTS", "ubuntu:26.04"),
    img("ubuntu-24.04", "ubuntu", "Ubuntu", "24.04 LTS", "ubuntu:24.04"),
    img("ubuntu-22.04", "ubuntu", "Ubuntu", "22.04 LTS", "ubuntu:22.04"),
    img("debian-13", "debian", "Debian", "13", "images:debian/13"),
    img("debian-12", "debian", "Debian", "12", "images:debian/12"),
    img("debian-11", "debian", "Debian", "11", "images:debian/11"),
    img("debian-14", "debian", "Debian", "14 (testing)", "images:debian/14"),
    img("debian-sid", "debian", "Debian", "Sid", "images:debian/sid"),
    img("alpine-3.24", "alpine", "Alpine", "3.24", "images:alpine/3.24"),
    img("alpine-3.23", "alpine", "Alpine", "3.23", "images:alpine/3.23"),
    img("alpine-3.22", "alpine", "Alpine", "3.22", "images:alpine/3.22"),
    img("alpine-3.21", "alpine", "Alpine", "3.21", "images:alpine/3.21"),
    img("alpine-edge", "alpine", "Alpine", "Edge", "images:alpine/edge"),
    img("rocky-9", "rocky", "Rocky Linux", "9", "images:rockylinux/9"),
    img("rocky-8", "rocky", "Rocky Linux", "8", "images:rockylinux/8"),
    img("alma-9", "alma", "AlmaLinux", "9", "images:almalinux/9"),
    img("alma-8", "alma", "AlmaLinux", "8", "images:almalinux/8"),
    img("centos-10", "centos", "CentOS Stream", "10", "images:centos/10-Stream"),
    img("centos-9", "centos", "CentOS Stream", "9", "images:centos/9-Stream"),
    img("fedora-44", "fedora", "Fedora", "44", "images:fedora/44"),
    img("fedora-43", "fedora", "Fedora", "43", "images:fedora/43"),
    img("amazon-2023", "amazon", "Amazon Linux", "2023", "images:amazonlinux/2023"),
    img("arch", "arch", "Arch Linux", "Rolling", "images:archlinux"),
    img("gentoo-systemd", "gentoo", "Gentoo", "systemd", "images:gentoo/systemd"),
    img("gentoo-openrc", "gentoo", "Gentoo", "OpenRC", "images:gentoo/openrc"),
    img("oracle-9", "oracle", "Oracle Linux", "9", "images:oracle/9"),
    img("oracle-8", "oracle", "Oracle Linux", "8", "images:oracle/8"),
    img("openeuler-24.03", "openeuler", "openEuler", "24.03", "images:openeuler/24.03"),
    img("opensuse-16.0", "opensuse", "openSUSE", "16.0", "images:opensuse/16.0"),
    img(
        "opensuse-tumbleweed",
        "opensuse",
        "openSUSE",
        "Tumbleweed",
        "images:opensuse/tumbleweed",
    ),
    img("devuan-excalibur", "devuan", "Devuan", "Excalibur", "images:devuan/excalibur"),
    img("devuan-daedalus", "devuan", "Devuan", "Daedalus", "images:devuan/daedalus"),
    img("mint-21.3", "mint", "Linux Mint", "21.3", "images:mint/21.3"),
    img("alt-p11", "alt", "ALT Linux", "p11", "images:alt/p11"),
    img("alt-sisyphus", "alt", "ALT Linux", "Sisyphus", "images:alt/Sisyphus"),
];

impl Image {
    pub fn to_json(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

/// IMAGES as an array of {id, family, name, version, alias}.
pub fn images_json() -> Value {
    Value::Array(IMAGES.iter().map(Image::to_json).collect())
}

pub fn disabled_images() -> HashSet<String> {
    let raw = get_setting("disabled_images");
    let raw = if raw.is_empty() { "[]".to_string() } else { raw };
    match serde_json::from_str::<Value>(&raw) {
        // `new Set(x)` takes the items of an array, or the characters of a string.
        Ok(Value::Array(items)) => items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        Ok(Value::String(s)) => s.chars().map(|c| c.to_string()).collect(),
        _ => HashSet::new(),
    }
}

/// The images the administrator has not turned off.
pub fn available_image_list() -> Vec<&'static Image> {
    let off = disabled_images();
    IMAGES.iter().filter(|i| !off.contains(i.id)).collect()
}

pub fn available_images() -> Value {
    Value::Array(available_image_list().into_iter().map(Image::to_json).collect())
}

pub fn image_by_id(id: &str) -> Option<&'static Image> {
    IMAGES.iter().find(|i| i.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::set_setting;

    #[test]
    fn ids_are_unique_and_every_image_has_an_alias() {
        let ids: HashSet<_> = IMAGES.iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), IMAGES.len());
        let re = regex::Regex::new(r"^(ubuntu|images):\S+$").unwrap();
        for i in IMAGES {
            assert!(re.is_match(i.alias), "{}", i.alias);
        }
        assert_eq!(image_by_id("ubuntu-24.04").map(|i| i.alias), Some("ubuntu:24.04"));
        assert!(image_by_id("nope").is_none());
        assert!(image_by_id("").is_none());
        assert_eq!(
            images_json()[0].to_string(),
            r#"{"id":"ubuntu-26.04","family":"ubuntu","name":"Ubuntu","version":"26.04 LTS","alias":"ubuntu:26.04"}"#
        );
    }

    #[test]
    fn images_the_administrator_turned_off_are_not_offered() {
        let _g = crate::instances::tests::db_lock();
        set_setting("disabled_images", r#"["ubuntu-22.04","arch"]"#);
        let ids: Vec<_> = available_image_list().iter().map(|i| i.id).collect();
        assert!(!ids.contains(&"ubuntu-22.04"));
        assert!(!ids.contains(&"arch"));
        assert!(ids.contains(&"ubuntu-24.04"));
        set_setting("disabled_images", "not json");
        assert_eq!(available_image_list().len(), IMAGES.len());
        set_setting("disabled_images", "[]");
    }
}
