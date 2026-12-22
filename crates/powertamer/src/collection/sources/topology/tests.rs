//! Synthetic Windows record buffers, built field by field from the documented layout. No
//! machine's real dump is stored here (AGENTS.md, machine-specific data).

use super::*;

fn lp(group: u16, number: u8) -> LogicalProcessor {
    LogicalProcessor { group, number }
}

#[derive(Default)]
struct Builder(Vec<u8>);

impl Builder {
    fn record(&mut self, relationship: u32, body: &[u8]) -> &mut Self {
        let size = (HEADER + body.len()) as u32;
        self.0.extend_from_slice(&relationship.to_le_bytes());
        self.0.extend_from_slice(&size.to_le_bytes());
        self.0.extend_from_slice(body);
        self
    }

    fn affinities(body: &mut Vec<u8>, masks: &[(u16, u64)]) {
        for &(group, mask) in masks {
            body.extend_from_slice(&mask.to_le_bytes());
            body.extend_from_slice(&group.to_le_bytes());
            body.extend_from_slice(&[0; 6]);
        }
    }

    fn processor(
        &mut self,
        relationship: u32,
        smt: bool,
        class: u8,
        masks: &[(u16, u64)],
    ) -> &mut Self {
        let mut body = vec![u8::from(smt), class];
        body.extend_from_slice(&[0; 20]);
        body.extend_from_slice(&(masks.len() as u16).to_le_bytes());
        Self::affinities(&mut body, masks);
        self.record(relationship, &body)
    }

    fn core(&mut self, smt: bool, class: u8, group: u16, mask: u64) -> &mut Self {
        self.processor(RELATION_PROCESSOR_CORE, smt, class, &[(group, mask)])
    }

    fn package(&mut self, masks: &[(u16, u64)]) -> &mut Self {
        self.processor(RELATION_PROCESSOR_PACKAGE, false, 0, masks)
    }

    /// `group_count` 0 reproduces the layout before Windows 11 (reserved count, one mask).
    fn cache(
        &mut self,
        level: u8,
        kind: u32,
        size: u32,
        group_count: u16,
        masks: &[(u16, u64)],
    ) -> &mut Self {
        let mut body = vec![level, 8];
        body.extend_from_slice(&64u16.to_le_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&kind.to_le_bytes());
        body.extend_from_slice(&[0; 18]);
        body.extend_from_slice(&group_count.to_le_bytes());
        Self::affinities(&mut body, masks);
        self.record(RELATION_CACHE, &body)
    }

    fn groups(&mut self, groups: &[(u8, u64)]) -> &mut Self {
        let mut body = Vec::new();
        body.extend_from_slice(&(groups.len() as u16).to_le_bytes());
        body.extend_from_slice(&(groups.len() as u16).to_le_bytes());
        body.extend_from_slice(&[0; 20]);
        for &(maximum, mask) in groups {
            body.push(maximum);
            body.push(mask.count_ones() as u8);
            body.extend_from_slice(&[0; 38]);
            body.extend_from_slice(&mask.to_le_bytes());
        }
        self.record(RELATION_GROUP, &body)
    }

    fn numa(&mut self) -> &mut Self {
        self.record(1, &[0; 32])
    }

    fn bytes(&self) -> &[u8] {
        &self.0
    }
}

fn cpu_set(group: u16, number: u8, core: u8, class: u8, flags: u8) -> Vec<u8> {
    let mut record = Vec::new();
    record.extend_from_slice(&32u32.to_le_bytes());
    record.extend_from_slice(&CPU_SET_INFORMATION.to_le_bytes());
    record.extend_from_slice(&(0x100 + u32::from(number)).to_le_bytes());
    record.extend_from_slice(&group.to_le_bytes());
    record.extend_from_slice(&[number, core, 0, 0, class, flags]);
    record.extend_from_slice(&[0; 4]);
    record.extend_from_slice(&0u64.to_le_bytes());
    record
}

/// A hybrid processor: two performance cores with SMT (class 1) and four efficiency cores
/// (class 0), one package, one group.
fn hybrid() -> Builder {
    let mut b = Builder::default();
    b.groups(&[(64, 0xff)])
        .package(&[(0, 0xff)])
        .core(true, 1, 0, 0b0000_0011)
        .core(true, 1, 0, 0b0000_1100)
        .core(false, 0, 0, 0b0001_0000)
        .core(false, 0, 0, 0b0010_0000)
        .core(false, 0, 0, 0b0100_0000)
        .core(false, 0, 0, 0b1000_0000)
        .cache(1, 2, 48 * 1024, 1, &[(0, 0b11)])
        .cache(3, 0, 24 * 1024 * 1024, 1, &[(0, 0xff)])
        .numa();
    b
}

#[test]
fn hybrid_cores_keep_their_class_and_smt() {
    let topology = parse_logical_processor_information(hybrid().bytes()).unwrap();
    assert_eq!(topology.logical_processor_count(), 8);
    assert_eq!(topology.cores.len(), 6);
    assert_eq!(topology.cores[0].logical, vec![lp(0, 0), lp(0, 1)]);
    assert!(topology.cores[0].smt);
    // A higher efficiency class is the more performant core.
    assert_eq!(topology.cores[0].efficiency_class, 1);
    assert_eq!(topology.cores[5].efficiency_class, 0);
    assert!(!topology.cores[5].smt);
    assert!(topology.cores.iter().all(|core| core.package == 0));
    assert_eq!(topology.caches[0].kind, CacheKind::Data);
    assert_eq!(topology.caches[1].logical.len(), 8);
    assert_eq!(topology.core_of(lp(0, 3)), Some(1));
}

#[test]
fn symmetric_processor_without_smt() {
    let mut b = Builder::default();
    b.groups(&[(4, 0b1111)]).package(&[(0, 0b1111)]);
    for bit in 0..4 {
        b.core(false, 0, 0, 1 << bit);
    }
    let topology = parse_logical_processor_information(b.bytes()).unwrap();
    assert_eq!(topology.cores.len(), 4);
    assert!(
        topology
            .cores
            .iter()
            .all(|c| c.efficiency_class == 0 && !c.smt)
    );
}

/// Two processor groups and two packages; a package may span groups.
#[test]
fn two_processor_groups() {
    let mut b = Builder::default();
    b.groups(&[(64, u64::MAX), (64, 0xffff)])
        .package(&[(0, u64::MAX)])
        .package(&[(1, 0xffff)]);
    for bit in (0..64).step_by(2) {
        b.core(true, 0, 0, 0b11 << bit);
    }
    for bit in (0..16).step_by(2) {
        b.core(true, 0, 1, 0b11 << bit);
    }
    b.cache(3, 0, 32 << 20, 2, &[(0, u64::MAX), (1, 0xffff)]);
    let topology = parse_logical_processor_information(b.bytes()).unwrap();
    assert_eq!(topology.groups.len(), 2);
    assert_eq!(topology.logical_processor_count(), 80);
    assert_eq!(topology.logical_processors().count(), 80);
    assert_eq!(
        topology.cores.last().unwrap().logical,
        vec![lp(1, 14), lp(1, 15)]
    );
    assert_eq!(topology.cores.last().unwrap().package, 1);
    assert_eq!(topology.caches[0].logical.len(), 80);
}

#[test]
fn cache_record_from_before_windows_11() {
    let mut b = hybrid();
    b.cache(2, 0, 2 << 20, 0, &[(0, 0b1100)]);
    let topology = parse_logical_processor_information(b.bytes()).unwrap();
    assert_eq!(
        topology.caches.last().unwrap().logical,
        vec![lp(0, 2), lp(0, 3)]
    );
}

#[test]
fn zero_size_record_is_rejected_not_looped() {
    let mut buf = hybrid().0;
    let at = buf.len();
    buf.extend_from_slice(&RELATION_PROCESSOR_CORE.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&[0; 40]);
    assert_eq!(
        parse_logical_processor_information(&buf),
        Err(TopologyError::ZeroSize { offset: at })
    );
}

#[test]
fn truncated_buffer_is_rejected() {
    let buf = hybrid().0;
    for cut in [1, 7, 30, buf.len() - 1] {
        let result = parse_logical_processor_information(&buf[..cut]);
        assert!(
            matches!(result, Err(TopologyError::Truncated { .. })),
            "{cut}: {result:?}"
        );
    }
}

#[test]
fn record_shorter_than_its_kind_is_truncated() {
    let mut b = hybrid();
    b.record(RELATION_PROCESSOR_CORE, &[0, 0, 0]);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Truncated { .. })
    ));
}

#[test]
fn missing_group_record() {
    let mut b = Builder::default();
    b.package(&[(0, 1)]).core(false, 0, 0, 1);
    assert_eq!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::MissingGroups)
    );
}

#[test]
fn incomplete_topology_is_refused() {
    // A processor in two cores.
    let mut b = Builder::default();
    b.groups(&[(2, 0b11)])
        .package(&[(0, 0b11)])
        .core(false, 0, 0, 0b11)
        .core(false, 0, 0, 0b10);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Inconsistent(_))
    ));
    // An active processor in no core.
    let mut b = Builder::default();
    b.groups(&[(2, 0b11)])
        .package(&[(0, 0b11)])
        .core(false, 0, 0, 0b01);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Inconsistent(_))
    ));
    // A core on an inactive processor.
    let mut b = Builder::default();
    b.groups(&[(4, 0b01)])
        .package(&[(0, 0b01)])
        .core(false, 0, 0, 0b01)
        .core(false, 0, 0, 0b10);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Inconsistent(_))
    ));
}

#[test]
fn cpu_sets_attach_and_report_parking() {
    let mut topology = parse_logical_processor_information(hybrid().bytes()).unwrap();
    let mut buf = Vec::new();
    for number in (0u8..8).rev() {
        let class = u8::from(number < 4);
        let flags = if number == 7 { SET_PARKED } else { 0 };
        buf.extend(cpu_set(0, number, number / 2, class, flags));
    }
    let sets = parse_cpu_sets(&buf).unwrap();
    topology.attach_cpu_sets(sets).unwrap();
    assert_eq!(topology.cpu_sets.len(), 8);
    assert_eq!(topology.cpu_sets[0].processor, lp(0, 0));
    assert!(topology.cpu_sets[7].parked);
    assert!(!topology.cpu_sets[0].parked);
    assert_eq!(topology.cpu_sets[0].efficiency_class, 1);
}

#[test]
fn cpu_sets_must_cover_every_processor_once() {
    let topology = parse_logical_processor_information(hybrid().bytes()).unwrap();
    let mut short = Vec::new();
    for number in 0u8..7 {
        short.extend(cpu_set(0, number, 0, 0, 0));
    }
    let mut t = topology.clone();
    assert!(t.attach_cpu_sets(parse_cpu_sets(&short).unwrap()).is_err());
    let mut doubled = short.clone();
    doubled.extend(cpu_set(0, 0, 0, 0, 0));
    let mut t = topology.clone();
    assert!(
        t.attach_cpu_sets(parse_cpu_sets(&doubled).unwrap())
            .is_err()
    );
    let mut stranger = short;
    stranger.extend(cpu_set(1, 0, 0, 0, 0));
    let mut t = topology;
    assert!(
        t.attach_cpu_sets(parse_cpu_sets(&stranger).unwrap())
            .is_err()
    );
}

#[test]
fn cpu_set_records_advance_by_their_own_size() {
    // A longer record (a future Windows) and a record of another type are both walked over.
    let mut buf = Vec::new();
    let mut long = cpu_set(0, 0, 0, 0, 0);
    long[0..4].copy_from_slice(&40u32.to_le_bytes());
    long.extend_from_slice(&[0; 8]);
    buf.extend(long);
    let mut other = vec![0u8; 16];
    other[0..4].copy_from_slice(&16u32.to_le_bytes());
    other[4..8].copy_from_slice(&7u32.to_le_bytes());
    buf.extend(other);
    buf.extend(cpu_set(0, 1, 0, 0, 0));
    let sets = parse_cpu_sets(&buf).unwrap();
    assert_eq!(sets.len(), 2);
    assert_eq!(sets[1].processor, lp(0, 1));
}

#[test]
fn malformed_cpu_set_buffers() {
    let mut zero = cpu_set(0, 0, 0, 0, 0);
    zero[0..4].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(
        parse_cpu_sets(&zero),
        Err(TopologyError::ZeroSize { offset: 0 })
    );
    let whole = cpu_set(0, 0, 0, 0, 0);
    assert!(matches!(
        parse_cpu_sets(&whole[..20]),
        Err(TopologyError::Truncated { .. })
    ));
    let mut short = vec![0u8; 12];
    short[0..4].copy_from_slice(&12u32.to_le_bytes());
    assert!(matches!(
        parse_cpu_sets(&short),
        Err(TopologyError::Truncated { .. })
    ));
}

#[test]
fn processor_records_need_their_group_count() {
    // A core lies in exactly one group.
    for masks in [&[][..], &[(0, 0b01), (0, 0b10)][..]] {
        let mut b = Builder::default();
        b.groups(&[(64, 0b11)]).package(&[(0, 0b11)]);
        b.processor(RELATION_PROCESSOR_CORE, false, 0, masks);
        assert!(matches!(
            parse_logical_processor_information(b.bytes()),
            Err(TopologyError::Inconsistent(_))
        ));
    }
    // A package needs at least one group.
    let mut b = Builder::default();
    b.groups(&[(64, 0b1)]).package(&[]).core(false, 0, 0, 0b1);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Inconsistent(_))
    ));
}

#[test]
fn a_package_spanning_two_groups() {
    let mut b = Builder::default();
    b.groups(&[(2, 0b11), (2, 0b11)])
        .package(&[(0, 0b11), (1, 0b11)]);
    for (group, bit) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        b.core(false, 0, group, 1 << bit);
    }
    let topology = parse_logical_processor_information(b.bytes()).unwrap();
    assert_eq!(topology.packages[0].logical.len(), 4);
    assert!(topology.cores.iter().all(|core| core.package == 0));
}

#[test]
fn a_mask_array_must_fit_its_record() {
    // A core whose last mask lacks its reserved padding is truncated, not read short.
    let mut b = Builder::default();
    b.groups(&[(64, 0b1)]).package(&[(0, 0b1)]);
    let mut body = vec![0u8, 0];
    body.extend_from_slice(&[0; 20]);
    body.extend_from_slice(&1u16.to_le_bytes());
    Builder::affinities(&mut body, &[(0, 0b1)]);
    body.truncate(body.len() - 6);
    b.record(RELATION_PROCESSOR_CORE, &body);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Truncated { .. })
    ));
    // A cache whose count names more masks than its record holds is truncated too.
    let mut c = hybrid();
    let mut body = vec![3u8, 8];
    body.extend_from_slice(&64u16.to_le_bytes());
    body.extend_from_slice(&(1u32 << 20).to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes());
    body.extend_from_slice(&[0; 18]);
    body.extend_from_slice(&2u16.to_le_bytes());
    Builder::affinities(&mut body, &[(0, 0xff)]);
    c.record(RELATION_CACHE, &body);
    assert!(matches!(
        parse_logical_processor_information(c.bytes()),
        Err(TopologyError::Truncated { .. })
    ));
}

#[test]
fn a_longer_processor_record_is_walked_by_its_size() {
    let mut b = Builder::default();
    b.groups(&[(64, 0b1)]).package(&[(0, 0b1)]);
    let mut body = vec![0u8, 0];
    body.extend_from_slice(&[0; 20]);
    body.extend_from_slice(&1u16.to_le_bytes());
    Builder::affinities(&mut body, &[(0, 0b1)]);
    body.extend_from_slice(&[0; 8]);
    b.record(RELATION_PROCESSOR_CORE, &body);
    assert_eq!(
        parse_logical_processor_information(b.bytes())
            .unwrap()
            .cores
            .len(),
        1
    );
}

#[test]
fn duplicates_and_impossible_counts_are_inconsistent() {
    // A cache naming the same processors twice.
    let mut b = hybrid();
    b.cache(2, 0, 1 << 20, 2, &[(0, 0b11), (0, 0b11)]);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Inconsistent(_))
    ));
    // A group with more active processors than its maximum.
    let mut b = Builder::default();
    b.groups(&[(1, 0b11)])
        .package(&[(0, 0b11)])
        .core(false, 0, 0, 0b01)
        .core(false, 0, 0, 0b10);
    assert!(matches!(
        parse_logical_processor_information(b.bytes()),
        Err(TopologyError::Inconsistent(_))
    ));
    // Two CPU sets with one id.
    let mut topology = parse_logical_processor_information(hybrid().bytes()).unwrap();
    let mut sets = parse_cpu_sets(
        &(0..8u8)
            .flat_map(|number| cpu_set(0, number, number / 2, 0, 0))
            .collect::<Vec<_>>(),
    )
    .unwrap();
    sets[1].id = sets[0].id;
    assert!(matches!(
        topology.attach_cpu_sets(sets),
        Err(TopologyError::Inconsistent(_))
    ));
}
