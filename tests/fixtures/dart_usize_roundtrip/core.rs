pub struct SizeReport {
    pub size: usize,
}

const CASES: [usize; 3] = [(1 << 53) + 1, i64::MAX as usize + 1, usize::MAX];

pub fn report_case(case: u32) -> SizeReport {
    SizeReport {
        size: CASES[case as usize],
    }
}

pub fn report_argument(value: usize) -> SizeReport {
    SizeReport { size: value }
}

pub fn argument_is_case(value: usize, case: u32) -> bool {
    value == CASES[case as usize]
}
