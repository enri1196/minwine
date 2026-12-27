//! Tokens copied, filtered, changed and asked (D1300).

use nt_types::token::{access as ta, class as tc, filter as tf, group};

use super::*;

const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
/// S-1-5-32-545, Users; a SID no token here has.
const USERS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x21, 2, 0, 0];
const STRANGER: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x99, 9, 0, 0];
const MANDATORY: u32 = group::MANDATORY | group::ENABLED_BY_DEFAULT | group::ENABLED;

type Group = (Vec<u8>, u32);

impl T {
    fn process_token(&mut self, access: u32) -> u64 {
        self.new_handle(Sysno::NtOpenProcessToken, &[ME, u64::from(access), OUT])
    }

    /// `NtDuplicateToken`'s arguments with the quality of service of `level`.
    fn copy_args(&self, token: u64, access: u32, level: u32, kind: u64) -> [u64; 6] {
        const QOS: u64 = OA + 0x80;
        self.put_words(QOS, &[12, level, 0]);
        let mut oa = ObjectAttributes::new(0, 0);
        oa.security_quality_of_service = QOS;
        self.m.write_pod(GuestPtr::new(OA), &oa).unwrap();
        [token, u64::from(access), OA, 0, kind, OUT]
    }

    /// An impersonation token at `level`.
    fn impersonation(&mut self, token: u64, level: u32) -> u64 {
        let a = self.copy_args(token, 0, level, 2);
        self.new_handle(Sysno::NtDuplicateToken, &a)
    }

    fn ask(&mut self, token: u64, class: u32) -> NtStatus {
        self.nt(Sysno::NtQueryInformationToken, &[token, u64::from(class), INFO, 0x4000, LEN])
    }

    fn number(&mut self, token: u64, class: u32) -> u32 {
        let a = [token, u64::from(class), INFO, 4, LEN];
        assert_eq!(self.nt(Sysno::NtQueryInformationToken, &a), NtStatus::SUCCESS, "class {class}");
        assert_eq!(self.word(LEN), 4, "class {class}");
        self.word(INFO)
    }

    /// `TokenHasRestrictions`, one byte.
    fn has_restrictions(&mut self, token: u64) -> u8 {
        assert_eq!(self.ask(token, tc::HAS_RESTRICTIONS), NtStatus::SUCCESS);
        assert_eq!(self.word(LEN), 1);
        self.m.read_vec(INFO, 1).unwrap()[0]
    }

    fn sid_at(&self, p: u64) -> Vec<u8> {
        let n = self.m.read_vec(p + 1, 1).unwrap()[0];
        self.m.read_vec(p, 8 + 4 * usize::from(n)).unwrap()
    }

    /// The `TOKEN_GROUPS` at `at`.
    fn groups_at(&self, at: u64) -> Vec<Group> {
        (0..u64::from(self.word(at)))
            .map(|i| {
                let e = at + 8 + 16 * i;
                (self.sid_at(self.m.read_u64(e).unwrap()), self.word(e + 8))
            })
            .collect()
    }

    fn groups_of(&mut self, token: u64, class: u32) -> Vec<Group> {
        assert_eq!(self.ask(token, class), NtStatus::SUCCESS, "class {class}");
        self.groups_at(INFO)
    }

    fn attributes(&mut self, token: u64, sid: &[u8]) -> Option<u32> {
        self.groups_of(token, tc::GROUPS).into_iter().find(|(s, _)| s == sid).map(|(_, a)| a)
    }

    fn privileges(&mut self, token: u64) -> Vec<(u32, u32)> {
        assert_eq!(self.ask(token, tc::PRIVILEGES), NtStatus::SUCCESS);
        (0..u64::from(self.word(INFO))).map(|i| (self.word(INFO + 4 + 12 * i), self.word(INFO + 12 + 12 * i))).collect()
    }

    /// `groups` as `TOKEN_GROUPS` at `at`, their SIDs after them.
    fn put_groups(&self, at: u64, groups: &[(&[u8], u32)]) -> u64 {
        self.put_words(at, &[groups.len() as u32, 0]);
        let mut sid = at + 8 + 16 * groups.len() as u64;
        for (i, (s, a)) in groups.iter().enumerate() {
            let e = at + 8 + 16 * i as u64;
            self.put_words(e, &[sid as u32, 0, *a, 0]);
            self.poke(sid, s);
            sid += 32;
        }
        at
    }

    fn set_token(&mut self, token: u64, class: u32, value: &[u8]) -> NtStatus {
        self.poke(IN, value);
        self.nt(Sysno::NtSetInformationToken, &[token, u64::from(class), IN, value.len() as u64])
    }

    /// `NtFilterToken` of `token` into `OUT`.
    fn filter(&mut self, token: u64, flags: u32, disable: u64, delete: u64, restrict: u64) -> (NtStatus, u64) {
        self.m.write_u64(OUT, 0).unwrap();
        let s = self.nt(Sysno::NtFilterToken, &[token, u64::from(flags), disable, delete, restrict, OUT]);
        (s, self.m.read_u64(OUT).unwrap())
    }
}

#[test]
fn a_process_opens_its_token_with_every_right() {
    let mut t = T::new("p05-all-access");
    let all = t.process_token(ta::ALL);
    // Each handle is to the one token: a change through one shows in another.
    let query = t.process_token(ta::QUERY);
    t.put_words(IN, &[1, 19, 0, 2]);
    assert_eq!(t.nt(Sysno::NtAdjustPrivilegesToken, &[all, 0, IN, 0, 0, 0]), NtStatus::SUCCESS);
    assert!(t.privileges(query).contains(&(19, 2)));
    assert_eq!(t.nt(Sysno::NtAdjustPrivilegesToken, &[query, 0, IN, 0, 0, 0]), NtStatus::ACCESS_DENIED);
}

#[test]
fn what_a_token_says_of_itself() {
    let mut t = T::new("p05-classes");
    let h = t.process_token(ta::QUERY | ta::QUERY_SOURCE);
    let groups = t.groups_of(h, tc::GROUPS);
    assert_eq!(t.attributes(h, &EVERYONE), Some(MANDATORY));
    assert_eq!(t.attributes(h, &USERS), Some(MANDATORY));
    // One logon SID, and the label last.
    let logon = t.groups_of(h, tc::LOGON_SID);
    assert_eq!(logon.len(), 1);
    assert_eq!(logon[0].1 & group::LOGON_ID, group::LOGON_ID);
    assert!(groups.contains(&logon[0]));
    assert_eq!(groups.last().unwrap(), &(vec![1, 1, 0, 0, 0, 0, 0, 16, 0, 0x20, 0, 0], 0x60));
    // The primary group is one of them.
    assert_eq!(t.ask(h, tc::PRIMARY_GROUP), NtStatus::SUCCESS);
    let primary = t.sid_at(t.m.read_u64(INFO).unwrap());
    assert!(groups.iter().any(|(s, _)| *s == primary));

    assert_eq!(t.ask(h, tc::STATISTICS), NtStatus::SUCCESS);
    assert_eq!(t.word(LEN), 56);
    assert_eq!([24, 28, 40, 44].map(|o| t.word(INFO + o)), [1, 0, groups.len() as u32, 5]);
    let id = t.word(INFO);
    assert_ne!(id, 0);
    assert_eq!(t.ask(h, tc::SOURCE), NtStatus::SUCCESS);
    assert_eq!(t.word(LEN), 16);

    // TOKEN_GROUPS_AND_PRIVILEGES: the user and the groups, no restricting
    // SID, five privileges.
    assert_eq!(t.ask(h, tc::GROUPS_AND_PRIVILEGES), NtStatus::SUCCESS);
    let all = t.m.read_pod(GuestPtr::<nt_types::token::TokenGroupsAndPrivileges>::new(INFO)).unwrap();
    assert_eq!((all.sid_count, all.restricted_sid_count, all.restricted_sids), (groups.len() as u32 + 1, 0, 0));
    assert_eq!((all.privilege_count, all.privilege_length), (5, 60));
    assert_eq!(t.ask(h, tc::USER), NtStatus::SUCCESS);
    let user = t.sid_at(t.m.read_u64(INFO).unwrap());
    assert_eq!(t.ask(h, tc::GROUPS_AND_PRIVILEGES), NtStatus::SUCCESS);
    assert_eq!(t.sid_at(t.m.read_u64(all.sids).unwrap()), user);
    assert_eq!(t.word(all.privileges), 19);

    for (class, want) in [
        (tc::TYPE, 1),
        (tc::SANDBOX_INERT, 0),
        (tc::ELEVATION_TYPE, 1),
        (tc::ELEVATION, 0),
        (tc::VIRTUALIZATION_ALLOWED, 1),
        (tc::VIRTUALIZATION_ENABLED, 0),
        (tc::UI_ACCESS, 0),
        (tc::IS_APP_CONTAINER, 0),
        (tc::IS_RESTRICTED, 0),
        (tc::MANDATORY_POLICY, 3),
    ] {
        assert_eq!(t.number(h, class), want, "class {class}");
    }
    assert_eq!(t.has_restrictions(h), 0);
    // No other length than a TOKEN_ELEVATION's.
    assert_eq!((t.ask(h, tc::ELEVATION), t.word(LEN)), (NtStatus::INFO_LENGTH_MISMATCH, 4));
    assert_eq!((t.ask(h, tc::PROCESS_TRUST_LEVEL), t.word(LEN)), (NtStatus::SUCCESS, 8));
    assert_eq!(t.m.read_u64(INFO).unwrap(), 0);
    for class in [tc::RESTRICTED_SIDS, tc::CAPABILITIES, tc::DEVICE_GROUPS] {
        assert_eq!(t.groups_of(h, class), [], "class {class}");
    }
    assert_eq!(t.ask(h, tc::IMPERSONATION_LEVEL), NtStatus::INVALID_INFO_CLASS);
    t.put_words(LEN, &[0]);
    let linked = [h, u64::from(tc::LINKED_TOKEN), INFO, 8, LEN];
    assert_eq!(t.nt(Sysno::NtQueryInformationToken, &linked), NtStatus::NO_SUCH_LOGON_SESSION);
    assert_eq!(t.word(LEN), 8);
    // Not known: 0 and past the last; known but not answered here: 22.
    for (class, want) in
        [(0, NtStatus::INVALID_INFO_CLASS), (tc::MAX, NtStatus::INVALID_INFO_CLASS), (22, NtStatus::NOT_IMPLEMENTED)]
    {
        assert_eq!(t.ask(h, class), want, "class {class}");
    }
    // The source needs TOKEN_QUERY_SOURCE.
    let weak = t.process_token(ta::QUERY);
    assert_eq!(t.ask(weak, tc::SOURCE), NtStatus::ACCESS_DENIED);
    // Too small, with the size; past the page; and the other handles.
    let q = |h: u64, buffer: u64, n: u64| [h, u64::from(tc::GROUPS), buffer, n, LEN];
    let nr = Sysno::NtQueryInformationToken;
    assert_eq!(t.nt(nr, &q(h, INFO, 8)), NtStatus::BUFFER_TOO_SMALL);
    assert!(t.word(LEN) > 8);
    assert_eq!(t.nt(nr, &q(h, PAST, 0x4000)), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.nt(nr, &q(STALE, INFO, 0x4000)), NtStatus::INVALID_HANDLE);
    let e = t.an_event();
    assert_eq!(t.nt(nr, &q(e, INFO, 0x4000)), NtStatus::OBJECT_TYPE_MISMATCH);
    // The pseudo-handles: the process's token, and a thread's that has none.
    assert_eq!(t.nt(nr, &q(-4i64 as u64, INFO, 0x4000)), NtStatus::SUCCESS);
    assert_eq!(t.nt(nr, &q(-5i64 as u64, INFO, 0x4000)), NtStatus::NO_TOKEN);
    assert_eq!(t.nt(nr, &q(-6i64 as u64, INFO, 0x4000)), NtStatus::SUCCESS);
}

#[test]
fn an_elevated_tokens_linked_one_is_limited() {
    let mut t = T::new("p05-linked");
    t.b.set_elevated(true);
    const ADMINISTRATORS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];
    let h = t.process_token(ta::QUERY);
    assert_eq!(t.attributes(h, &ADMINISTRATORS), Some(MANDATORY | group::OWNER));
    let nr = Sysno::NtQueryInformationToken;
    assert_eq!(t.nt(nr, &[h, u64::from(tc::LINKED_TOKEN), INFO, 8, LEN]), NtStatus::SUCCESS);
    let linked = t.m.read_u64(INFO).unwrap();
    assert_eq!(t.attributes(linked, &ADMINISTRATORS), Some(group::USE_FOR_DENY_ONLY));
    assert_eq!((t.number(linked, tc::ELEVATION_TYPE), t.number(linked, tc::ELEVATION)), (3, 0));
    assert_eq!((t.number(linked, tc::TYPE), t.number(linked, tc::IMPERSONATION_LEVEL)), (2, 1));
    for length in [0, 4, 9] {
        t.put_words(LEN, &[0]);
        let a = [h, u64::from(tc::LINKED_TOKEN), INFO, length, LEN];
        assert_eq!(t.nt(nr, &a), NtStatus::INFO_LENGTH_MISMATCH);
        assert_eq!(t.word(LEN), 8);
    }
}

#[test]
fn a_token_is_copied() {
    let mut t = T::new("p05-duplicate");
    let nr = Sysno::NtDuplicateToken;
    let own = t.process_token(ta::ALL);
    let imp = t.impersonation(own, 2);
    assert_eq!((t.number(imp, tc::TYPE), t.number(imp, tc::IMPERSONATION_LEVEL)), (2, 2));
    // No access asked: the handle's own, so the copy can be changed, and the
    // process's token does not change with it.
    t.put_words(IN, &[1, 19, 0, 2]);
    assert_eq!(t.nt(Sysno::NtAdjustPrivilegesToken, &[imp, 0, IN, 0, 0, 0]), NtStatus::SUCCESS);
    assert!(t.privileges(imp).contains(&(19, 2)));
    assert!(t.privileges(own).contains(&(19, 0)));
    // What is enabled only.
    let mut a = t.copy_args(own, ta::QUERY, 2, 1);
    a[3] = 1;
    let effective = t.new_handle(nr, &a);
    assert_eq!(t.privileges(effective), [(23, 3)]);
    // No OBJECT_ATTRIBUTES: an anonymous copy, that cannot be more again.
    let anonymous = t.new_handle(nr, &[own, 0, 0, 0, 2, OUT]);
    assert_eq!(t.number(anonymous, tc::IMPERSONATION_LEVEL), 0);
    for (from, level, kind) in [(anonymous, 1, 2), (anonymous, 0, 1)] {
        let a = t.copy_args(from, 0, level, kind);
        assert_eq!(t.nt(nr, &a), NtStatus::BAD_IMPERSONATION_LEVEL);
    }
    // An impersonation token's primary copy.
    let a = t.copy_args(imp, 0, 0, 1);
    let primary = t.new_handle(nr, &a);
    assert_eq!(t.number(primary, tc::TYPE), 1);

    let weak = t.process_token(ta::QUERY);
    let e = t.an_event();
    for (h, want) in [
        (weak, NtStatus::ACCESS_DENIED),
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, NtStatus::INVALID_HANDLE),
        (0, NtStatus::INVALID_HANDLE),
    ] {
        let a = t.copy_args(h, 0, 2, 2);
        assert_eq!(t.nt(nr, &a), want);
    }
    let a = t.copy_args(own, 0, 2, 3);
    assert_eq!(t.nt(nr, &a), NtStatus::INVALID_PARAMETER, "no such type");
    let a = t.copy_args(own, 0, 4, 2);
    assert_eq!(t.nt(nr, &a), NtStatus::BAD_IMPERSONATION_LEVEL);
    let a = t.copy_args(own, 0x0100_0000, 2, 2);
    assert_eq!(t.nt(nr, &a), NtStatus::ACCESS_DENIED, "no token right");
    for (i, v, want) in [
        (2, UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (2, OA + 1, NtStatus::DATATYPE_MISALIGNMENT),
        (5, 0, NtStatus::ACCESS_VIOLATION),
        (5, UNMAPPED, NtStatus::ACCESS_VIOLATION),
    ] {
        let mut a = t.copy_args(own, 0, 2, 2);
        a[i] = v;
        assert_eq!(t.nt(nr, &a), want, "argument {i} = {v:#x}");
    }
    let a = t.copy_args(own, 0, 2, 2);
    t.m.write_u32(OA, 7).unwrap();
    assert_eq!(t.nt(nr, &a), NtStatus::INVALID_PARAMETER, "a wrong length");
}

#[test]
fn a_token_is_filtered() {
    let mut t = T::new("p05-filter");
    let own = t.process_token(ta::ALL);
    let disable = t.put_groups(IN, &[(&USERS, 0), (&STRANGER, 0)]);
    let delete = t.put_words(IN + 0x200, &[2, 19, 0, 0, 20, 0, 0]);
    let restrict = t.put_groups(IN + 0x300, &[(&EVERYONE, 0), (&USERS, 0)]);
    let (s, r) = t.filter(own, 0, disable, delete, restrict);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.attributes(r, &USERS), Some(group::USE_FOR_DENY_ONLY));
    assert_eq!(t.attributes(own, &USERS), Some(MANDATORY));
    assert_eq!(t.privileges(r).len(), 4);
    let sids = t.groups_of(r, tc::RESTRICTED_SIDS);
    assert_eq!(sids, [(EVERYONE.to_vec(), MANDATORY), (USERS.to_vec(), MANDATORY)]);
    assert_eq!((t.number(r, tc::IS_RESTRICTED), t.has_restrictions(r)), (1, 1));
    assert_eq!(t.number(r, tc::TYPE), 1);
    // A restricted one restricted again: what both lists have.
    let restrict = t.put_groups(IN + 0x300, &[(&STRANGER, 0), (&USERS, 0)]);
    let (s, twice) = t.filter(r, 0, 0, 0, restrict);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.groups_of(twice, tc::RESTRICTED_SIDS), [(USERS.to_vec(), MANDATORY)]);
    // DISABLE_MAX_PRIVILEGE keeps SeChangeNotifyPrivilege; SANDBOX_INERT.
    let (s, least) = t.filter(own, tf::DISABLE_MAX_PRIVILEGE | tf::SANDBOX_INERT, 0, 0, 0);
    assert_eq!(s, NtStatus::SUCCESS);
    assert_eq!(t.privileges(least), [(23, 3)]);
    assert_eq!((t.number(least, tc::SANDBOX_INERT), t.number(least, tc::IS_RESTRICTED)), (1, 0));
    // LUA_TOKEN: a user with one token still has one.
    let (_, lua) = t.filter(own, tf::LUA_TOKEN, 0, 0, 0);
    assert_eq!((t.number(lua, tc::ELEVATION_TYPE), t.has_restrictions(lua)), (1, 1));
    // SANDBOX_INERT restricts nothing, and other flags mean nothing.
    for flags in [tf::SANDBOX_INERT, 0x100] {
        let (s, same) = t.filter(own, flags, 0, 0, 0);
        assert_eq!((s, t.has_restrictions(same)), (NtStatus::SUCCESS, 0), "flags {flags:#x}");
    }

    let bad = t.put_groups(IN + 0x300, &[(&USERS, 4)]);
    assert_eq!(t.filter(own, 0, 0, 0, bad).0, NtStatus::INVALID_PARAMETER, "attributes must be 0");
    let huge = t.put_words(IN + 0x300, &[0x10_0000, 0]);
    for (disable, delete) in [(huge, 0), (0, huge)] {
        assert_eq!(t.filter(own, 0, disable, delete, 0).0, NtStatus::INVALID_PARAMETER);
    }
    for (disable, delete) in [(UNMAPPED, 0), (0, UNMAPPED), (PAST, 0)] {
        t.put_words(PAST, &[4, 0]);
        assert_eq!(t.filter(own, 0, disable, delete, 0).0, NtStatus::ACCESS_VIOLATION);
    }
    let null_sid = t.put_words(IN + 0x300, &[1, 0, 0, 0, 0, 0]);
    assert_eq!(t.filter(own, 0, null_sid, 0, 0).0, NtStatus::ACCESS_VIOLATION);
    let bad_sid = t.put_groups(IN + 0x300, &[(&[9; 12], 0)]);
    assert_eq!(t.filter(own, 0, bad_sid, 0, 0).0, NtStatus::INVALID_SID);
    let weak = t.process_token(ta::QUERY);
    let e = t.an_event();
    for (h, want) in [
        (weak, NtStatus::ACCESS_DENIED),
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, NtStatus::INVALID_HANDLE),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        assert_eq!(t.filter(h, 0, 0, 0, 0).0, want, "{h:#x}");
    }
    assert_eq!(t.nt(Sysno::NtFilterToken, &[own, 0, 0, 0, 0, 0]), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn groups_are_adjusted() {
    let mut t = T::new("p05-groups");
    let nr = Sysno::NtAdjustGroupsToken;
    let own = t.process_token(ta::ALL);
    // Every group here is mandatory: none can be disabled.
    t.put_groups(IN, &[(&USERS, 0)]);
    assert_eq!(t.nt(nr, &[own, 0, IN, 0, 0, 0]), NtStatus::CANT_DISABLE_MANDATORY);
    t.put_groups(IN, &[(&USERS, group::ENABLED), (&STRANGER, group::ENABLED)]);
    assert_eq!(t.nt(nr, &[own, 0, IN, 0x1000, INFO, LEN]), NtStatus::NOT_ALL_ASSIGNED);
    assert_eq!((t.word(INFO), t.word(LEN)), (0, 8), "nothing changed");
    assert_eq!(t.nt(nr, &[own, 1, 0, 0, 0, 0]), NtStatus::SUCCESS);
    // A deny-only group cannot be enabled.
    let (_, r) = t.filter(own, 0, IN, 0, 0);
    t.put_groups(IN, &[(&USERS, group::ENABLED)]);
    assert_eq!(t.nt(nr, &[r, 0, IN, 0, 0, 0]), NtStatus::CANT_ENABLE_DENY_ONLY);

    let weak = t.process_token(ta::QUERY);
    let blind = t.process_token(ta::ADJUST_GROUPS);
    let e = t.an_event();
    for (h, previous, want) in [
        (weak, 0, NtStatus::ACCESS_DENIED),
        (blind, INFO, NtStatus::ACCESS_DENIED),
        (blind, 0, NtStatus::SUCCESS),
        (e, 0, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, 0, NtStatus::INVALID_HANDLE),
    ] {
        assert_eq!(t.nt(nr, &[h, 0, IN, 0x100, previous, LEN]), want, "{h:#x}");
    }
    assert_eq!(t.nt(nr, &[own, 0, IN, 3, INFO, LEN]), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.word(LEN), 8);
    for (new, want) in [
        (0, NtStatus::INVALID_PARAMETER),
        (UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (IN + 1, NtStatus::DATATYPE_MISALIGNMENT),
    ] {
        assert_eq!(t.nt(nr, &[own, 0, new, 0, 0, 0]), want);
    }
    t.put_words(IN, &[0x10_0000, 0]);
    assert_eq!(t.nt(nr, &[own, 0, IN, 0, 0, 0]), NtStatus::INVALID_PARAMETER);
}

#[test]
fn a_tokens_defaults_are_set() {
    let mut t = T::new("p05-set");
    let own = t.process_token(ta::ALL);
    let sid = |t: &mut T, class: u32, sid: &[u8]| {
        t.poke(IN + 0x100, sid);
        t.set_token(own, class, &(IN + 0x100).to_le_bytes())
    };
    assert_eq!(sid(&mut t, tc::PRIMARY_GROUP, &USERS), NtStatus::SUCCESS);
    assert_eq!(t.ask(own, tc::PRIMARY_GROUP), NtStatus::SUCCESS);
    assert_eq!(t.sid_at(t.m.read_u64(INFO).unwrap()), USERS);
    assert_eq!(sid(&mut t, tc::PRIMARY_GROUP, &STRANGER), NtStatus::INVALID_PRIMARY_GROUP);
    assert_eq!(sid(&mut t, tc::OWNER, &USERS), NtStatus::INVALID_OWNER, "not SE_GROUP_OWNER");
    assert_eq!(sid(&mut t, tc::OWNER, &[3; 12]), NtStatus::INVALID_SID);
    assert_eq!(t.ask(own, tc::USER), NtStatus::SUCCESS);
    let user = t.sid_at(t.m.read_u64(INFO).unwrap());
    assert_eq!(sid(&mut t, tc::OWNER, &user), NtStatus::SUCCESS);
    // An empty DACL, then none.
    assert_eq!(sid(&mut t, tc::DEFAULT_DACL, &[2, 0, 8, 0, 0, 0, 0, 0]), NtStatus::SUCCESS);
    assert_eq!(t.ask(own, tc::DEFAULT_DACL), NtStatus::SUCCESS);
    assert_eq!(t.word(LEN), 16);
    assert_eq!(sid(&mut t, tc::DEFAULT_DACL, &[2, 0, 7, 0, 0, 0, 0, 0]), NtStatus::INVALID_ACL);
    assert_eq!(t.set_token(own, tc::DEFAULT_DACL, &[0; 8]), NtStatus::SUCCESS);
    assert_eq!(t.ask(own, tc::DEFAULT_DACL), NtStatus::SUCCESS);
    assert_eq!(t.m.read_u64(INFO).unwrap(), 0);
    // The integrity level goes down, never up.
    let label = |t: &mut T, rid: u32| {
        let mut sid = vec![1, 1, 0, 0, 0, 0, 0, 16];
        sid.extend(rid.to_le_bytes());
        t.poke(IN + 0x100, &sid);
        t.set_token(own, tc::INTEGRITY_LEVEL, &[(IN + 0x100).to_le_bytes(), 0x20u64.to_le_bytes()].concat())
    };
    assert_eq!(label(&mut t, 0x1000), NtStatus::SUCCESS);
    assert_eq!(t.ask(own, tc::INTEGRITY_LEVEL), NtStatus::SUCCESS);
    assert_eq!(t.word(INFO + 24), 0x1000);
    assert_eq!(label(&mut t, 0x2000), NtStatus::PRIVILEGE_NOT_HELD);
    t.poke(IN + 0x100, &USERS);
    let value = [(IN + 0x100).to_le_bytes(), 0x20u64.to_le_bytes()].concat();
    assert_eq!(t.set_token(own, tc::INTEGRITY_LEVEL, &value), NtStatus::INVALID_LABEL);
    // A ULONG: virtualization is allowed; the rest needs a privilege.
    let one = 1u32.to_le_bytes();
    assert_eq!(t.set_token(own, tc::VIRTUALIZATION_ENABLED, &one), NtStatus::SUCCESS);
    assert_eq!(t.number(own, tc::VIRTUALIZATION_ENABLED), 1);
    for class in [tc::SESSION_ID, tc::ORIGIN, tc::UI_ACCESS, tc::MANDATORY_POLICY, tc::VIRTUALIZATION_ALLOWED] {
        assert_eq!(t.set_token(own, class, &[1; 8]), NtStatus::PRIVILEGE_NOT_HELD, "class {class}");
    }
    for class in [0, tc::USER, tc::GROUPS, tc::ELEVATION, 999] {
        assert_eq!(t.set_token(own, class, &[0; 8]), NtStatus::INVALID_INFO_CLASS, "class {class}");
    }
    assert_eq!(t.set_token(own, tc::OWNER, &[0; 4]), NtStatus::INFO_LENGTH_MISMATCH);
    let nr = Sysno::NtSetInformationToken;
    assert_eq!(t.nt(nr, &[own, u64::from(tc::OWNER), 0, 8]), NtStatus::ACCESS_VIOLATION);
    assert_eq!(t.nt(nr, &[own, u64::from(tc::INTEGRITY_LEVEL), PAST, 16]), NtStatus::ACCESS_VIOLATION);
    let weak = t.process_token(ta::QUERY);
    let e = t.an_event();
    for (h, want) in
        [(weak, NtStatus::ACCESS_DENIED), (e, NtStatus::OBJECT_TYPE_MISMATCH), (STALE, NtStatus::INVALID_HANDLE)]
    {
        assert_eq!(t.set_token(h, tc::VIRTUALIZATION_ENABLED, &one), want);
    }
}

#[test]
fn privileges_are_checked() {
    let mut t = T::new("p05-privileges");
    let nr = Sysno::NtPrivilegeCheck;
    let own = t.process_token(ta::QUERY);
    // PRIVILEGE_SET: change notify (enabled) and shut down (not).
    let set = |t: &T, control: u32| t.put_words(IN, &[2, control, 23, 0, 0, 19, 0, 0x8000_0000]);
    for (control, want) in [(1, 0), (0, 1)] {
        set(&t, control);
        assert_eq!(t.nt(nr, &[own, IN, RESULT]), NtStatus::SUCCESS);
        assert_eq!(t.m.read_vec(RESULT, 1).unwrap(), [want]);
        assert_eq!((t.word(IN + 16), t.word(IN + 28)), (0x8000_0000, 0));
    }
    let anonymous = {
        let all = t.process_token(ta::ALL);
        t.impersonation(all, 0)
    };
    let e = t.an_event();
    let blind = t.process_token(ta::DUPLICATE);
    for (h, p, r, want) in [
        (anonymous, IN, RESULT, NtStatus::BAD_IMPERSONATION_LEVEL),
        (blind, IN, RESULT, NtStatus::ACCESS_DENIED),
        (e, IN, RESULT, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, IN, RESULT, NtStatus::INVALID_HANDLE),
        (own, 0, RESULT, NtStatus::ACCESS_VIOLATION),
        (own, IN + 2, RESULT, NtStatus::DATATYPE_MISALIGNMENT),
        (own, IN, 0, NtStatus::ACCESS_VIOLATION),
    ] {
        assert_eq!(t.nt(nr, &[h, p, r]), want);
    }
    t.put_words(IN, &[u32::MAX, 0]);
    assert_eq!(t.nt(nr, &[own, IN, RESULT]), NtStatus::INVALID_PARAMETER);
    t.put_words(PAST, &[1, 0]);
    assert_eq!(t.nt(nr, &[own, PAST, RESULT]), NtStatus::ACCESS_VIOLATION);
}

#[test]
fn tokens_are_compared() {
    let mut t = T::new("p05-compare");
    let nr = Sysno::NtCompareTokens;
    let own = t.process_token(ta::ALL);
    let copy = t.impersonation(own, 2);
    let (_, least) = t.filter(own, tf::DISABLE_MAX_PRIVILEGE, 0, 0, 0);
    let weak = t.process_token(ta::DUPLICATE);
    let e = t.an_event();
    for (other, want) in [(own, 1), (copy, 1), (least, 0)] {
        assert_eq!(t.nt(nr, &[own, other, RESULT]), NtStatus::SUCCESS);
        assert_eq!(t.m.read_vec(RESULT, 1).unwrap(), [want]);
    }
    for (a, b, out, want) in [
        (own, weak, RESULT, NtStatus::ACCESS_DENIED),
        (own, e, RESULT, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, own, RESULT, NtStatus::INVALID_HANDLE),
        (own, 0, RESULT, NtStatus::INVALID_HANDLE),
        (own, own, 0, NtStatus::ACCESS_VIOLATION),
        (own, own, UNMAPPED, NtStatus::ACCESS_VIOLATION),
    ] {
        assert_eq!(t.nt(nr, &[a, b, out]), want);
    }
}

#[test]
fn a_thread_impersonates_the_anonymous_logon() {
    let mut t = T::new("p05-anonymous");
    let nr = Sysno::NtImpersonateAnonymousToken;
    assert_eq!(t.nt(nr, &[MY_THREAD]), NtStatus::SUCCESS);
    let h = t.new_handle(Sysno::NtOpenThreadToken, &[MY_THREAD, 8, 1, OUT]);
    assert_eq!(t.ask(h, tc::USER), NtStatus::SUCCESS);
    // S-1-5-7.
    assert_eq!(t.sid_at(t.m.read_u64(INFO).unwrap()), [1, 1, 0, 0, 0, 0, 0, 5, 7, 0, 0, 0]);
    assert_eq!(t.attributes(h, &EVERYONE), None);
    // The pseudo-handles of a thread that impersonates.
    for (h, kind) in [(-4i64, 1), (-5, 2), (-6, 2)] {
        assert_eq!(t.number(h as u64, tc::TYPE), kind);
    }
    let e = t.an_event();
    for (h, want) in [
        (e, NtStatus::OBJECT_TYPE_MISMATCH),
        (STALE, NtStatus::INVALID_HANDLE),
        (0, NtStatus::INVALID_HANDLE),
        (ME, NtStatus::OBJECT_TYPE_MISMATCH),
    ] {
        assert_eq!(t.nt(nr, &[h]), want, "{h:#x}");
    }
}

/// A self-relative descriptor, owned by a stranger, whose DACL is `aces`.
fn descriptor(aces: &[Vec<u8>]) -> Vec<u8> {
    let mut acl = vec![4u8, 0];
    acl.extend((8 + aces.concat().len() as u16).to_le_bytes());
    acl.extend((aces.len() as u32).to_le_bytes());
    acl.extend(aces.concat());
    let dacl = 20 + STRANGER.len() as u32;
    let mut sd = vec![1, 0, 4, 0x80];
    sd.extend([20u32, 20, 0, dacl].iter().flat_map(|w| w.to_le_bytes()));
    sd.extend(STRANGER);
    sd.extend(acl);
    sd
}

fn ace(kind: u8, mask: u32, guid: Option<[u8; 16]>, sid: &[u8]) -> Vec<u8> {
    let mut body = mask.to_le_bytes().to_vec();
    if let Some(g) = guid {
        body.extend(1u32.to_le_bytes());
        body.extend(g);
    }
    body.extend(sid);
    let mut a = vec![kind, 0];
    a.extend((4 + body.len() as u16).to_le_bytes());
    a.extend(body);
    a
}

#[test]
fn access_is_checked_by_type() {
    const SD: u64 = IN;
    const SELF: u64 = IN + 0x400;
    const TYPES: u64 = IN + 0x500;
    const GUIDS: u64 = IN + 0x600;
    const MAP: u64 = IN + 0x700;
    const PRIVILEGES: u64 = IN + 0x780;
    const STATUS: u64 = RESULT + 0x40;
    let mut t = T::new("p05-by-type");
    let own = t.process_token(ta::ALL);
    let imp = t.impersonation(own, 1);
    let (root, property) = ([1u8; 16], [2u8; 16]);
    // Reading (1) for everyone, writing (2) the property only for Users, and
    // 4 for the principal itself.
    let principal_self = [1u8, 1, 0, 0, 0, 0, 0, 5, 10, 0, 0, 0];
    let sd =
        descriptor(&[ace(0, 1, None, &EVERYONE), ace(5, 2, Some(property), &USERS), ace(0, 4, None, &principal_self)]);
    t.poke(SD, &sd);
    t.poke(SELF, &STRANGER);
    t.poke(GUIDS, &root);
    t.poke(GUIDS + 16, &property);
    t.poke(GUIDS + 32, &[3; 16]);
    t.put_words(TYPES, &[0, 0, GUIDS as u32, 0, 1, 0, GUIDS as u32 + 16, 0, 1, 0, GUIDS as u32 + 32, 0]);
    t.put_words(MAP, &[1, 2, 0, 7]);
    let args = |t: &T, desired: u64, length: u32| {
        t.put_words(LEN, &[length]);
        t.put_words(RESULT, &[0xAAAA_AAAA; 3]);
        t.put_words(STATUS, &[0xAAAA_AAAA; 3]);
        [SD, SELF, imp, desired, TYPES, 3, MAP, PRIVILEGES, LEN, RESULT, STATUS]
    };
    let (one, list) = (Sysno::NtAccessCheckByType, Sysno::NtAccessCheckByTypeResultList);
    let two = |t: &T, at: u64| (t.word(at), t.word(at + 4));
    let denied = NtStatus::ACCESS_DENIED.to_raw();
    let a = args(&t, 3, 20);
    assert_eq!(t.nt(list, &a), NtStatus::SUCCESS);
    // Each says what it is given of what was asked for, denied or not.
    assert_eq!((two(&t, RESULT), two(&t, STATUS)), ((1, 3), (denied, 0)));
    assert_eq!((t.word(RESULT + 8), t.word(STATUS + 8)), (1, denied), "another property");
    let a = args(&t, 3, 20);
    assert_eq!(t.nt(one, &a), NtStatus::SUCCESS);
    assert_eq!((two(&t, RESULT), t.word(STATUS)), ((0, 0xAAAA_AAAA), denied), "the root's answer only");
    let a = args(&t, 1, 20);
    assert_eq!(t.nt(one, &a), NtStatus::SUCCESS);
    assert_eq!((t.word(RESULT), t.word(STATUS)), (1, 0));
    // PRINCIPAL_SELF stands for the SID given.
    t.poke(SELF, &USERS);
    let a = args(&t, 5, 20);
    assert_eq!(t.nt(one, &a), NtStatus::SUCCESS);
    assert_eq!((t.word(RESULT), t.word(STATUS)), (5, 0));

    // Without types the first checks as NtAccessCheck does; the second
    // refuses, as it does a list that is no tree.
    let mut a = args(&t, 1, 20);
    a[5] = 0;
    assert_eq!((t.nt(one, &a), t.nt(list, &a)), (NtStatus::SUCCESS, NtStatus::INVALID_PARAMETER));
    t.put_words(TYPES + 16, &[0]);
    let a = args(&t, 1, 20);
    assert_eq!((t.nt(one, &a), t.nt(list, &a)), (NtStatus::INVALID_PARAMETER, NtStatus::INVALID_PARAMETER));
    t.put_words(TYPES + 16, &[1]);
    let a = args(&t, 1, 4);
    assert_eq!(t.nt(one, &a), NtStatus::BUFFER_TOO_SMALL);
    assert_eq!(t.word(LEN), 20);

    let (query, e) = (t.process_token(ta::QUERY), t.an_event());
    for (i, v, want) in [
        (0, 0, NtStatus::INVALID_SECURITY_DESCR),
        (0, UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (1, UNMAPPED, NtStatus::ACCESS_VIOLATION),
        (2, query, NtStatus::NO_IMPERSONATION_TOKEN),
        (2, e, NtStatus::OBJECT_TYPE_MISMATCH),
        (2, STALE, NtStatus::INVALID_HANDLE),
        (3, 0x8000_0000, NtStatus::GENERIC_NOT_MAPPED),
        (4, 0, NtStatus::ACCESS_VIOLATION),
        (4, PAST, NtStatus::ACCESS_VIOLATION),
        (5, 0xFFFF_FFFF, NtStatus::INVALID_PARAMETER),
        (6, 0, NtStatus::ACCESS_VIOLATION),
        (7, 0, NtStatus::ACCESS_VIOLATION),
        (8, 0, NtStatus::ACCESS_VIOLATION),
        (9, 0, NtStatus::ACCESS_VIOLATION),
        (10, 0, NtStatus::ACCESS_VIOLATION),
    ] {
        let mut a = args(&t, 1, 20);
        a[i] = v;
        for nr in [one, list] {
            assert_eq!(t.nt(nr, &a), want, "{nr:?}: argument {i} = {v:#x}");
        }
    }
    // No PRIVILEGE_SET, whatever is asked for: the length stays if there is one
    // (run 51923981536, D1326).
    for (length, desired) in [(20, 1), (4, 1), (1, 1), (20, 0x8000_0000)] {
        let mut a = args(&t, desired, length);
        a[7] = 0;
        let plain = [SD, imp, desired, MAP, 0, LEN, RESULT, STATUS];
        for (nr, a) in [(one, &a[..]), (list, &a[..]), (Sysno::NtAccessCheck, &plain[..])] {
            assert_eq!(t.nt(nr, a), NtStatus::ACCESS_VIOLATION, "{nr:?}: {length} {desired:#x}");
            assert_eq!((t.word(LEN), t.word(RESULT)), (length, 0xAAAA_AAAA));
        }
    }
    let mut a = args(&t, 1, 0);
    a[7] = 0;
    for (nr, a) in [(one, &a[..]), (list, &a[..]), (Sysno::NtAccessCheck, &[SD, imp, 1, MAP, 0, LEN, RESULT, STATUS])] {
        t.put_words(LEN, &[0]);
        assert_eq!(t.nt(nr, a), NtStatus::BUFFER_TOO_SMALL, "{nr:?}");
        assert_eq!((t.word(LEN), t.word(RESULT)), (20, 0xAAAA_AAAA));
    }
    // An anonymous client's token identifies nobody.
    let anonymous = t.impersonation(own, 0);
    let mut a = args(&t, 1, 20);
    a[2] = anonymous;
    assert_eq!(t.nt(one, &a), NtStatus::BAD_IMPERSONATION_LEVEL);
}

#[test]
fn a_restricted_token_passes_both_checks() {
    const MAP: u64 = IN + 0x700;
    let mut t = T::new("p05-restricted");
    let own = t.process_token(ta::ALL);
    let restrict = t.put_groups(IN + 0x300, &[(&STRANGER, 0)]);
    let deny = t.put_groups(IN + 0x400, &[(&USERS, 0)]);
    let (_, r) = t.filter(own, 0, deny, 0, restrict);
    let imp = t.impersonation(r, 2);
    t.put_words(MAP, &[1, 2, 0, 7]);
    let mut check = |aces: &[Vec<u8>], desired: u64| {
        t.poke(IN + 0x800, &descriptor(aces));
        t.put_words(LEN, &[20]);
        let a = [IN + 0x800, imp, desired, MAP, IN + 0x780, LEN, RESULT, RESULT + 4];
        assert_eq!(t.nt(Sysno::NtAccessCheck, &a), NtStatus::SUCCESS);
        t.word(RESULT + 4) == 0
    };
    let (allow, deny) = (|m, s: &[u8]| ace(0, m, None, s), |m, s: &[u8]| ace(1, m, None, s));
    assert!(!check(&[allow(1, &EVERYONE)], 1), "its restricting SID is not allowed");
    assert!(check(&[allow(1, &EVERYONE), allow(1, &STRANGER)], 1));
    assert!(!check(&[allow(1, &STRANGER)], 1), "nor are its own SIDs");
    assert!(!check(&[allow(1, &USERS), allow(1, &STRANGER)], 1), "a deny-only group allows nothing");
    assert!(!check(&[deny(1, &USERS), allow(1, &EVERYONE), allow(1, &STRANGER)], 1), "and denies");
}

#[test]
fn a_restricted_token_keeps_a_sid_and_its_kind() {
    let mut t = T::new("p05-restricted-empty");
    let own = t.process_token(ta::ALL);
    let one = t.put_groups(IN + 0x300, &[(&EVERYONE, 0)]);
    let (_, world) = t.filter(own, 0, 0, 0, one);
    let (_, writing) = t.filter(own, tf::WRITE_RESTRICTED, 0, 0, one);
    // Another list with nothing in common, for every access and for writing.
    let other = t.put_groups(IN + 0x300, &[(&USERS, 0)]);
    let sd = descriptor(&[ace(0, 3, None, &USERS), ace(0, 3, None, &EVERYONE)]);
    let full = t.max_access(world, &sd);
    assert_eq!(full, 3);
    for (token, flags, list, want) in [
        (world, 0, other, NtStatus::INVALID_PARAMETER),
        (world, tf::WRITE_RESTRICTED, other, NtStatus::INVALID_PARAMETER),
        (writing, 0, other, NtStatus::INVALID_PARAMETER),
    ] {
        assert_eq!(t.filter(token, flags, 0, 0, list).0, want, "flags {flags:#x}");
    }
    // One restricted for every access is not made one for writing only; the
    // other way it goes.
    let one = t.put_groups(IN + 0x300, &[(&EVERYONE, 0)]);
    assert_eq!(t.filter(world, tf::WRITE_RESTRICTED, 0, 0, one).0, NtStatus::INVALID_PARAMETER);
    let (s, again) = t.filter(writing, 0, 0, 0, one);
    assert_eq!((s, t.number(again, tc::IS_RESTRICTED), t.max_access(again, &sd)), (NtStatus::SUCCESS, 1, 3));
}

impl T {
    /// What `MAXIMUM_ALLOWED` gives a token on `sd`: 0 when it is denied.
    fn max_access(&mut self, token: u64, sd: &[u8]) -> u32 {
        const MAXIMUM_ALLOWED: u64 = 0x0200_0000;
        let imp = self.impersonation(token, 2);
        self.poke(IN + 0x800, sd);
        self.put_words(IN + 0x700, &[1, 2, 4, 0xF_0007]);
        self.put_words(LEN, &[20]);
        let a = [IN + 0x800, imp, MAXIMUM_ALLOWED, IN + 0x700, IN + 0x780, LEN, RESULT, RESULT + 4];
        assert_eq!(self.nt(Sysno::NtAccessCheck, &a), NtStatus::SUCCESS);
        assert_eq!(self.nt(Sysno::NtClose, &[imp]), NtStatus::SUCCESS);
        self.word(RESULT)
    }
}

/// Over many tokens filtered again and again and many DACLs: what a filtered
/// token may do, the one it was made from may do too. The one thing left out
/// is a deny entry for a restricting SID the filter dropped: the lists'
/// intersection, which Learn asks for, no longer has it to deny.
#[test]
fn a_filter_never_gives_what_its_token_lacked() {
    let mut t = T::new("p05-filter-property");
    let own = t.process_token(ta::ALL);
    assert_eq!(t.ask(own, tc::USER), NtStatus::SUCCESS);
    let user = t.sid_at(t.m.read_u64(INFO).unwrap());
    let owner_rights = [1u8, 1, 0, 0, 0, 0, 0, 3, 4, 0, 0, 0];
    let pool: [&[u8]; 5] = [&EVERYONE, &USERS, &STRANGER, &user, &owner_rights];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut below = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) % n
    };
    let (mut lost, mut kept, mut refused) = (0, 0, 0);
    for _ in 0..400 {
        let mut made = Vec::new();
        let mut parent = own;
        for _ in 0..1 + below(3) {
            let mut some = |n: u64| -> Vec<&[u8]> { pool[..4].iter().copied().filter(|_| below(n) == 0).collect() };
            let (disable, restrict) = (some(3), some(2));
            let flags = [0, tf::WRITE_RESTRICTED, tf::DISABLE_MAX_PRIVILEGE, tf::LUA_TOKEN][below(4) as usize];
            let list = |t: &T, at: u64, l: &[&[u8]]| t.put_groups(at, &l.iter().map(|s| (*s, 0)).collect::<Vec<_>>());
            let (disable, restrict) = (list(&t, IN, &disable), list(&t, IN + 0x300, &restrict));
            let (s, child) = t.filter(parent, flags, disable, 0, restrict);
            if s == NtStatus::INVALID_PARAMETER {
                // No SID in both lists, or writing only after every access.
                refused += 1;
                continue;
            }
            assert_eq!(s, NtStatus::SUCCESS);
            made.push(child);
            let of = |t: &mut T, h: u64| t.groups_of(h, tc::RESTRICTED_SIDS);
            let (before, after) = (of(&mut t, parent), of(&mut t, child));
            for _ in 0..6 {
                let mut aces = Vec::new();
                for _ in 0..below(6) {
                    let (deny, sid) = (below(3) == 0, pool[below(5) as usize]);
                    let dropped = before.iter().any(|(s, _)| s == sid) && !after.iter().any(|(s, _)| s == sid);
                    // An owner's rights are denied by its own SID's place.
                    if deny && (dropped || sid == owner_rights && before.len() > after.len()) {
                        continue;
                    }
                    let mask = [1, 2, 4, 3, 7, 0x4_0000][below(6) as usize];
                    let mut e = ace(deny.into(), mask, None, sid);
                    e[1] = if below(6) == 0 { 8 } else { 0 };
                    aces.push(e);
                }
                let mut sd = descriptor(&aces);
                if below(2) == 0 {
                    // Owned by the user: its SID after the DACL.
                    let at = sd.len() as u32;
                    sd[4..8].copy_from_slice(&at.to_le_bytes());
                    sd.extend(&user);
                }
                let (had, has) = (t.max_access(parent, &sd), t.max_access(child, &sd));
                assert_eq!(has & !had, 0, "{had:#x} then {has:#x}, flags {flags:#x}, {before:?} {after:?} {sd:?}");
                (lost, kept) = (lost + u32::from(has != had), kept + u32::from(has == had && has != 0));
            }
            parent = child;
        }
        for h in made {
            assert_eq!(t.nt(Sysno::NtClose, &[h]), NtStatus::SUCCESS);
        }
    }
    assert!(lost > 200 && kept > 200 && refused < 400, "the tokens and lists say something: {lost} {kept} {refused}");
}

/// Learn's "Mandatory Integrity Control" through the call: a low token does
/// not write an object without a label, which the DACL would let it.
#[test]
fn a_low_token_does_not_write_what_is_medium() {
    let mut t = T::new("p05-integrity-check");
    let own = t.process_token(ta::ALL);
    let a = t.copy_args(own, 0, 0, 1);
    let low = t.new_handle(Sysno::NtDuplicateToken, &a);
    let sd = descriptor(&[ace(0, 0xF_0007, None, &EVERYONE)]);
    assert_eq!((t.max_access(own, &sd), t.max_access(low, &sd)), (0xF_0007, 0xF_0007));
    t.poke(IN + 0x100, &[1, 1, 0, 0, 0, 0, 0, 16, 0, 0x10, 0, 0]);
    let value = [(IN + 0x100).to_le_bytes(), 0x20u64.to_le_bytes()].concat();
    assert_eq!(t.set_token(low, tc::INTEGRITY_LEVEL, &value), NtStatus::SUCCESS);
    // Reading (1) and running (4) are left, and READ_CONTROL with them.
    assert_eq!((t.max_access(own, &sd), t.max_access(low, &sd)), (0xF_0007, 0x2_0005));
}
