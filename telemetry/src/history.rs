//! Minute aggregates. Disk access and chart reduction stay on the sampler thread.
use super::*;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn uptime_seconds() -> u64 {
    unsafe { GetTickCount64() / 1000 }
}

fn celsius(k: f64) -> Option<f64> {
    (233.15..=473.15).contains(&k).then_some(k - 273.15)
}

pub fn temperatures() -> Vec<(String, f64)> {
    // The thermal-zone counter is whole kelvins. It is firmware-specific and
    // need not be located on the CPU. Preserve the instance names verbatim.
    thread_local! {
        static ZONES:Counters=unsafe {
            let mut c=Counters{query:null_mut(),handles:Default::default()};
            if PdhOpenQueryW(null(),0,&mut c.query)==0{
                PdhAddEnglishCounterW(c.query,wide(r"\Thermal Zone Information(*)\Temperature").as_ptr(),0,&mut c.handles[0]);
            }
            c
        };
    }
    ZONES.with(|c| {
        if c.query.is_null()
            || c.handles[0].is_null()
            || unsafe { PdhCollectQueryData(c.query) } != 0
        {
            return vec![];
        }
        c.values(0)
            .into_iter()
            .filter_map(|(n, k)| Some((n, celsius(k)?)))
            .collect()
    })
}

const MINUTES: u64 = 10 * 24 * 60;
const BUCKETS: usize = 240;
const HEADER: &str =
    "unix_minute,cpu_pct,kernel_pct,ram_bytes,disk_Bps,net_Bps,gpu_pct,vram_bytes,warmest_zone_C\n";
const WIDTH: usize = 12 + 8 * 18 + 1;
pub type Values = [Option<f64>; 8];
type Series = [Vec<Option<f64>>; 8];
pub fn overview(s: &Sample) -> Values {
    [
        s.cpu,
        s.kernel,
        (s.total > 0.).then_some(s.used),
        s.disk,
        s.net,
        s.gpu,
        s.vram,
        s.temps.iter().map(|t| t.1).reduce(f64::max),
    ]
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 60
}

#[derive(Default, Clone, Copy)]
struct Mean {
    sum: [f64; 8],
    count: [u32; 8],
}
impl Mean {
    fn push(&mut self, values: Values) {
        for (i, x) in values.into_iter().enumerate() {
            if let Some(v) = x.filter(|v| v.is_finite()) {
                self.sum[i] += v;
                self.count[i] += 1;
            }
        }
    }
    fn values(&self) -> Values {
        std::array::from_fn(|i| (self.count[i] > 0).then(|| self.sum[i] / self.count[i] as f64))
    }
}
#[derive(Clone, Copy)]
struct Row {
    minute: u64,
    data: Values,
}
impl Row {
    fn encode(&self) -> String {
        use std::fmt::Write;
        let mut s = format!("{:>12}", self.minute);
        for x in self.data {
            match x {
                Some(v) => write!(s, ",{v:>17.8e}").unwrap(),
                None => s.push_str(",                 "),
            }
        }
        s.push('\n');
        s
    }
    fn decode(line: &str) -> Option<Self> {
        let mut fields = line.split(',').map(str::trim);
        let minute = fields.next()?.parse().ok()?;
        let mut data = [None; 8];
        for v in &mut data {
            let field = fields.next()?;
            if !field.is_empty() {
                let f = field.parse::<f64>().ok()?;
                if !f.is_finite() {
                    return None;
                }
                *v = Some(f);
            }
        }
        fields.next().is_none().then_some(Self { minute, data })
    }
}

fn offset(slot: u64) -> u64 {
    HEADER.len() as u64 + slot * WIDTH as u64
}
fn persist(mut file: &File, row: Row) -> io::Result<()> {
    let encoded = row.encode();
    if encoded.len() != WIDTH {
        return Err(io::ErrorKind::InvalidData.into());
    }
    file.seek(SeekFrom::Start(offset(row.minute % MINUTES)))?;
    file.write_all(encoded.as_bytes())
}

fn load(at: u64) -> io::Result<(File, Vec<Row>)> {
    let path = std::env::current_exe()?.with_file_name("pulse-history.csv");
    let mut options = OpenOptions::new();
    options.read(true).write(true).share_mode(1);
    let mut file = match options.open(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut f = options.create_new(true).open(&path)?;
            f.write_all(HEADER.as_bytes())?;
            f.write_all(
                format!("{}\n", " ".repeat(WIDTH - 1))
                    .repeat(MINUTES as usize)
                    .as_bytes(),
            )?;
            return Ok((f, Vec::new()));
        }
        result => result?,
    };
    if file.metadata()?.len() != offset(MINUTES) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let slots = bytes
        .strip_prefix(HEADER.as_bytes())
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut rows = Vec::new();
    for (i, chunk) in slots.as_chunks::<WIDTH>().0.iter().enumerate() {
        if chunk.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Some(r) = std::str::from_utf8(chunk).ok().and_then(Row::decode)
            && r.minute % MINUTES == i as u64
            && r.minute < at
            && at - r.minute <= MINUTES
        {
            rows.push(r)
        } else {
            file.seek(SeekFrom::Start(offset(i as u64)))?;
            file.write_all(format!("{}\n", " ".repeat(WIDTH - 1)).as_bytes())?;
        }
    }
    Ok((file, rows))
}

fn reduce(rows: &[Row], at: u64, step: u64) -> Series {
    let mut bins = [Mean::default(); BUCKETS];
    for r in rows {
        if r.minute >= at {
            continue;
        }
        let age = (at - 1 - r.minute) / step;
        if age < BUCKETS as u64 {
            bins[BUCKETS - 1 - age as usize].push(r.data)
        }
    }
    let mut series: Series = std::array::from_fn(|_| Vec::with_capacity(BUCKETS));
    for bucket in bins {
        for (col, value) in series.iter_mut().zip(bucket.values()) {
            col.push(value)
        }
    }
    series
}

#[derive(Clone)]
pub struct Archive {
    file: Option<Arc<File>>,
    rows: Arc<Vec<Row>>,
    series: Arc<[Series; 2]>,
    minute: u64,
    current: Mean,
}
impl Default for Archive {
    fn default() -> Self {
        let mut a = Self::empty();
        if let Ok((file, rows)) = load(a.minute) {
            a.file = Some(Arc::new(file));
            a.rows = Arc::new(rows);
            a.rebuild();
        }
        a
    }
}
impl Archive {
    pub fn empty() -> Self {
        Self {
            file: None,
            rows: Arc::default(),
            series: Arc::default(),
            minute: now(),
            current: Mean::default(),
        }
    }
    pub fn saving(&self) -> bool {
        self.file.is_some()
    }
    pub fn series(&self, ten_days: bool) -> &Series {
        &self.series[ten_days as usize]
    }
    fn rebuild(&mut self) {
        self.series = Arc::new([
            reduce(&self.rows, self.minute, 6),
            reduce(&self.rows, self.minute, 60),
        ]);
    }
    pub fn record(&mut self, s: &Sample) -> bool {
        self.record_at(now(), overview(s))
    }
    fn record_at(&mut self, at: u64, data: Values) -> bool {
        let rollover = at != self.minute;
        if rollover {
            let row = Row {
                minute: self.minute,
                data: self.current.values(),
            };
            let rows = Arc::make_mut(&mut self.rows);
            rows.retain(|r| r.minute < at && at - r.minute <= MINUTES);
            if row.minute < at && at - row.minute <= MINUTES && row.data.iter().any(Option::is_some)
            {
                if let Some(file) = &self.file
                    && persist(file, row).is_err()
                {
                    self.file = None
                }
                rows.push(row);
            }
            self.current = Mean::default();
            self.minute = at;
            self.rebuild();
        }
        self.current.push(data);
        rollover
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unit_conversion() {
        assert!((celsius(300.).unwrap() - 26.85).abs() < 0.001);
        assert_eq!(celsius(0.), None);
        assert_eq!(celsius(3000.), None);
    }
    #[test]
    fn fixed_records() {
        let r = Row {
            minute: 123,
            data: [
                Some(0.),
                Some(-2.),
                Some(1e12),
                Some(25.),
                None,
                None,
                None,
                None,
            ],
        };
        let txt = r.encode();
        assert_eq!(txt.len(), WIDTH);
        let parsed = Row::decode(&txt).unwrap();
        assert_eq!(parsed.minute, r.minute);
        assert_eq!(parsed.data, r.data);
        assert!(Row::decode("123,5").is_none());
    }
    #[test]
    fn averages_exclude_missing_values_and_keep_gaps() {
        let mut a = Archive::empty();
        a.minute = 20000;
        let mut data = [None; 8];
        data[0] = Some(20.);
        assert!(!a.record_at(20000, data));
        data[0] = Some(40.);
        data[3] = Some(10.);
        assert!(!a.record_at(20000, data));
        assert!(a.record_at(20001, data));
        assert_eq!(a.series(false)[0][239], Some(30.));
        assert_eq!(a.series(true)[3][239], Some(10.));
        a.record_at(20061, data);
        assert_eq!(a.series(false)[0][239], None);
        assert_eq!(a.series(false)[0][229], Some(30.));
        a.record_at(40000, data);
        assert!(a.rows.is_empty());
    }
}
