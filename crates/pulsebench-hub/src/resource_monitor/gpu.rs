//! PDH GPU samples grouped by observed PID, with raw engine/adapter names.

use std::collections::BTreeMap;
use std::mem::{size_of, MaybeUninit};
use std::ptr;

use serde::Serialize;
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};

const COUNTERS: [(&str, &str); 3] = [
    (r"\GPU Process Memory(*)\Dedicated Usage", "dedicated_bytes"),
    (r"\GPU Process Memory(*)\Shared Usage", "shared_bytes"),
    (r"\GPU Engine(*)\Utilization Percentage", "engine_percent"),
];
const MAX_BUFFER_BYTES: u32 = 16 * 1024 * 1024;

pub(super) struct GpuQuery {
    handle: isize,
    counters: [Option<isize>; COUNTERS.len()],
}

#[derive(Debug, Serialize)]
pub(super) struct GpuSample {
    metric: &'static str,
    instance: String,
    value: f64,
}

impl GpuQuery {
    pub(super) fn open() -> Option<Self> {
        let mut handle = 0;
        // SAFETY: a null data source selects live counters and handle is an initialized out-parameter.
        if unsafe { PdhOpenQueryW(ptr::null(), 0, &mut handle) } != 0 {
            return None;
        }
        Some(Self {
            handle,
            counters: COUNTERS.map(|(path, _)| {
                let path = path.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
                let mut counter = 0;
                // SAFETY: handle is live, path terminated and counter is a live out-parameter.
                (unsafe { PdhAddEnglishCounterW(handle, path.as_ptr(), 0, &mut counter) } == 0).then_some(counter)
            }),
        })
    }

    pub(super) fn sample(&self) -> BTreeMap<u32, Vec<GpuSample>> {
        // SAFETY: the query is owned by self and cannot close during this call.
        if unsafe { PdhCollectQueryData(self.handle) } != 0 {
            return BTreeMap::new();
        }
        let mut samples = BTreeMap::<u32, Vec<GpuSample>>::new();
        for ((_, metric), counter) in COUNTERS.into_iter().zip(self.counters) {
            if let Some(counter) = counter {
                read_array(counter, metric, &mut samples);
            }
        }
        samples
    }
}

impl Drop for GpuQuery {
    fn drop(&mut self) {
        // SAFETY: this query is closed once, after the last use of its counters.
        unsafe { PdhCloseQuery(self.handle) };
    }
}

fn read_array(counter: isize, metric: &'static str, samples: &mut BTreeMap<u32, Vec<GpuSample>>) {
    let (mut bytes, mut count) = (0, 0);
    // SAFETY: null output with zero capacity requests required storage.
    let status = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, ptr::null_mut()) };
    if status != PDH_MORE_DATA || bytes > MAX_BUFFER_BYTES {
        return;
    }
    let units = (bytes as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
    let mut buffer = Vec::<MaybeUninit<PDH_FMT_COUNTERVALUE_ITEM_W>>::with_capacity(units);
    buffer.resize_with(units, MaybeUninit::uninit);
    let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    // SAFETY: the buffer is correctly aligned and sized for the supplied byte count.
    let status = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, items) };
    if status != 0 || bytes as usize > units * size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() || count as usize > units {
        return;
    }
    // SAFETY: success initialized the returned array of count elements in buffer.
    let items = unsafe { std::slice::from_raw_parts(items, count as usize) };
    for item in items {
        if item.FmtValue.CStatus > 1 {
            continue;
        }
        // SAFETY: PDH initialized the double union member because we requested PDH_FMT_DOUBLE.
        let value = unsafe { item.FmtValue.Anonymous.doubleValue };
        if !value.is_finite() || value < 0.0 {
            continue;
        }
        let Some(instance) = instance_name(item.szName, &buffer, bytes as usize) else { continue };
        let Some(pid) = instance.strip_prefix("pid_").and_then(|rest| rest.split('_').next())
            .and_then(|pid| pid.parse::<u32>().ok()) else { continue };
        samples.entry(pid).or_default().push(GpuSample { metric, instance, value });
    }
}

fn instance_name(
    name: *const u16,
    buffer: &[MaybeUninit<PDH_FMT_COUNTERVALUE_ITEM_W>],
    bytes: usize,
) -> Option<String> {
    let base = buffer.as_ptr().addr();
    let address = name.addr();
    let offset = address.checked_sub(base)?;
    if offset >= bytes || address % size_of::<u16>() != 0 {
        return None;
    }
    // PDH guarantees that a successful returned array has terminated strings in its buffer.
    let limit = (bytes - offset) / size_of::<u16>();
    let mut length = 0;
    while length < limit {
        // SAFETY: this unit lies inside the successful PDH output and we stop at its terminator.
        let ch = unsafe { *name.add(length) };
        if ch == 0 {
            // SAFETY: the preceding loop established that all length units are valid and in-bounds.
            return Some(String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(name, length) }));
        }
        length += 1;
    }
    None
}
