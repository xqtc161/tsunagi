use rpsl::Object;
use russh::keys::PublicKey;
use std::{collections::HashMap, str::FromStr};

#[derive(Default)]
pub struct Registry {
    asns: HashMap<String, Vec<String>>,
    maintainers: HashMap<String, Vec<PublicKey>>,
}

impl Registry {
    pub fn authorizes(&self, asn: &str, key: &PublicKey) -> bool {
        let Some(maintainers) = self.asns.get(asn) else {
            return false;
        };
        maintainers.iter().any(|name| {
            self.maintainers
                .get(name)
                .is_some_and(|keys| keys.iter().any(|known| known.key_data() == key.key_data()))
        })
    }

    pub fn new(path: String) -> Self {
        let as_objects = std::fs::read_dir(std::format!("{}/data/aut-num/", path)).unwrap();
        let as_objects_parsed: Vec<Object> = as_objects
            .filter_map(|obj| {
                let path = obj.ok()?.path();
                let mut text = std::fs::read_to_string(path).ok()?;
                text.push('\n');
                Some(Object::into_owned(rpsl::parse_object(&text).ok()?))
            })
            .collect();
        let mnt_objects = std::fs::read_dir(std::format!("{}/data/mntner/", path)).unwrap();
        let mnt_objects_parsed: Vec<Object> = mnt_objects
            .filter_map(|obj| {
                let path = obj.ok()?.path();
                let mut text = std::fs::read_to_string(path).ok()?;
                text.push('\n');
                Some(Object::into_owned(rpsl::parse_object(&text).ok()?))
            })
            .collect();
        let mut registry = Self::default();
        for obj in as_objects_parsed {
            let Some(asn) = obj.get("aut-num").into_iter().next() else {
                continue;
            };
            let maintainers = obj
                .get("mnt-by")
                .into_iter()
                .map(|name| name.to_owned())
                .collect();

            registry.asns.insert(asn.to_owned(), maintainers);
        }

        for obj in mnt_objects_parsed {
            let Some(mnt) = obj.get("mntner").into_iter().next() else {
                continue;
            };
            let keys: Vec<PublicKey> = obj
                .get("auth")
                .into_iter()
                .filter_map(|value| PublicKey::from_str(value).ok())
                .collect();

            registry.maintainers.insert(mnt.to_owned(), keys);
        }

        registry
    }
}
