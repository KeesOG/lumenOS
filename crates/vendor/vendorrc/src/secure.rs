//! Vendor edge (D78): which of the maker's programs carry the phone's secure world (D149 (2)).
//!
//! A secure world has no disk or file system of its own: a daemon outside it keeps its files, its counter in the
//! storage chip's protected area and its programs for it, and the key store answers only once that daemon runs. No name
//! says which daemon that is, but the phone does, in one of two ways:
//! - its policy runs it in Android's `tee` domain (AOSP `public/tee.te`: "TEE daemon"), or
//! - the maker's own start-up starts it and waits for its word before it goes on (Samsung's, whose domain is their own).
use crate::script::{BOOT_EVENTS, POST_FS_DATA};
use crate::sepolicy::Rules;
use crate::{Scripts, Service};

/// The domain Android's policy keeps for the daemon of the secure world.
const TEE: &str = "tee";

/// A daemon of the maker's own: stays running, serves no HAL (those start when asked for), and is not on Android's
/// own partitions.
fn daemon(s: &Service) -> bool {
    !s.oneshot
        && s.interfaces.is_empty()
        && s.registers.is_empty()
        && s.argv.first().is_some_and(|p| p.starts_with("/vendor/") || p.starts_with("/odm/"))
}

/// The daemons the maker's start-up starts and waits for before `/data` is there: in one block of a boot event, a
/// `start` with a `wait_for_prop` after it. A wait for a service manager is not a wait for the daemon.
fn waited_for<'a>(scripts: &'a Scripts, prop: &dyn Fn(&str) -> Option<String>) -> Vec<&'a str> {
    let mut out = vec![];
    for event in BOOT_EVENTS.iter().take_while(|e| **e != POST_FS_DATA) {
        for a in scripts.actions.iter().filter(|a| a.on_event(event, prop)) {
            let mut started = vec![];
            for c in &a.commands {
                match c.as_slice() {
                    [verb, name] if verb == "start" => started.push(name.as_str()),
                    [verb, name, _] if verb == "wait_for_prop" && !name.ends_with("servicemanager.ready") => {
                        out.append(&mut started);
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// The services that carry the secure world, in the order the scripts name them. Empty: the phone names none (its secure
/// world needs none, or it has none).
pub fn daemons<'a>(scripts: &'a Scripts, rules: &Rules, prop: &dyn Fn(&str) -> Option<String>) -> Vec<&'a Service> {
    let waited = waited_for(scripts, prop);
    let started = |s: &Service| {
        !s.disabled || scripts.actions.iter().any(|a| BOOT_EVENTS.iter().any(|e| a.starts_on(e).any(|n| n == s.name)))
    };
    let tee = |s: &Service| {
        let domain = s.argv.first().and_then(|p| rules.domain_of_start(p, s.seclabel.as_deref()));
        domain.as_deref() == Some(TEE) && started(s)
    };
    scripts
        .services
        .iter()
        .filter(|s| daemon(s) && !s.argv.first().is_some_and(|p| rules.is_shell(p)))
        .filter(|s| waited.contains(&s.name.as_str()) || tee(s))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(rc: &str, rules: &Rules) -> Vec<String> {
        let mut s = Scripts::default();
        s.parse("/vendor/etc/init/x.rc", rc);
        daemons(&s, rules, &|_| None).iter().map(|s| s.name.clone()).collect()
    }

    /// A phone whose policy says it (Qualcomm's and Trusty's phones do).
    #[test]
    fn by_the_policys_domain() {
        let mut r = Rules::default();
        r.policy.read("(typetransition init tee_exec process tee)\n(typetransition init other_exec process other)\n");
        r.files.read(
            "/vendor/bin/teed u:object_r:tee_exec:s0\n/vendor/bin/load u:object_r:tee_exec:s0\n\
             /vendor/bin/other u:object_r:other_exec:s0\n",
        );
        let rc = "service a.teed /vendor/bin/teed\n class core\nservice off /vendor/bin/teed -x\n disabled\n\
                  service named /system/vendor/bin/teed -y\n disabled\nservice load /vendor/bin/load\n oneshot\n\
                  service other /vendor/bin/other\n class core\non post-fs\n start named\n";
        assert_eq!(names(rc, &r), ["a.teed", "named"], "one kept off, a one-time loader and another domain are not");
        assert!(names(rc, &Rules::default()).is_empty(), "no policy, no word of it");
    }

    /// A phone whose own start-up says it (Samsung's do).
    #[test]
    fn by_what_the_start_up_waits_for() {
        let rc = "service tz /vendor/bin/tzd\n class core\nservice later /vendor/bin/l\n class core\n\
                  service gfx /vendor/bin/g\n interface a@1.0::IG default\nservice sh /vendor/bin/i\n oneshot\n\
                  service data /vendor/bin/d\n class main\n\
                  on post-fs\n start gfx\n start sh\n wait_for_prop hwservicemanager.ready true\n start tz\n\
                  wait_for_prop vendor.tzd Ready\n start later\n\
                  on post-fs-data\n start data\n wait_for_prop vendor.d 1\n";
        assert_eq!(names(rc, &Rules::default()), ["tz"]);
        // The block holds only where its condition does.
        let other = "service tz /vendor/bin/tzd\non post-fs && property:ro.x=1\n start tz\n wait_for_prop v.t R\n";
        assert!(names(other, &Rules::default()).is_empty());
    }
}
