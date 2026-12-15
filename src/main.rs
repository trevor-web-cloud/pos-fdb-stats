#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod gui;
mod lang;
use lang::Lang;

use std::{
    collections::{BTreeMap, BTreeSet},
    env, ffi::OsString, fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");
fn release_version()->&'static str { PACKAGE_VERSION.strip_suffix(".0").unwrap_or(PACKAGE_VERSION) }
#[cfg(any(windows,test))]
const CONFIG_FILE_NAME: &str = "pos-fdb-stats.config.txt";
#[cfg(any(windows,test))]
fn config_path()->Option<PathBuf>{
    env::current_exe().ok()?.parent().map(|dir|dir.join(CONFIG_FILE_NAME))
}
#[cfg(any(windows,test))]
fn parse_default_folder_config(text:&str)->Option<PathBuf>{
    for line in text.lines(){
        let line=line.trim();
        if line.is_empty()||line.starts_with('#')||line.starts_with(';'){continue;}
        let Some((key,value))=line.split_once('=')else{continue};
        if !key.trim().eq_ignore_ascii_case("DefaultFolder"){continue;}
        let value=value.trim().trim_matches('"').trim();
        if !value.is_empty(){return Some(PathBuf::from(value));}
    }
    None
}
#[cfg(any(windows,test))]
fn read_default_folder_from(path:&Path)->Option<PathBuf>{
    parse_default_folder_config(&fs::read_to_string(path).ok()?)
}
#[cfg(any(windows,test))]
fn read_default_folder()->Option<PathBuf>{
    read_default_folder_from(&config_path()?)
}
#[cfg(any(windows,test))]
fn write_default_folder_to(path:&Path,folder:&Path)->Res<()>{
    let existing=fs::read_to_string(path).unwrap_or_default();
    let replacement=format!("DefaultFolder={}",folder.display());
    let mut lines:Vec<String>=Vec::new();
    let mut replaced=false;
    for line in existing.lines(){
        let is_default=line.split_once('=')
            .map(|(key,_)|key.trim().eq_ignore_ascii_case("DefaultFolder"))
            .unwrap_or(false);
        if is_default{
            if !replaced{lines.push(replacement.clone());replaced=true;}
        }else{
            lines.push(line.to_owned());
        }
    }
    if !replaced{
        if lines.is_empty(){
            lines.push("# POS2000 FDB Stats settings. DefaultFolder may be a local folder or an SMB UNC path.".to_owned());
        }
        lines.push(replacement);
    }
    fs::write(path,format!("{}\r\n",lines.join("\r\n")))
}
#[cfg(any(windows,test))]
fn save_default_folder(folder:&Path)->Res<()>{
    let path=config_path().ok_or_else(||invalid("could not locate the program folder for settings"))?;
    write_default_folder_to(&path,folder)
}
fn embedded_backup_timestamp(name:&str)->Option<String>{
    let stem=name.get(..name.len().checked_sub(4)?)?;
    let ext=name.get(name.len()-4..)?;
    if !ext.eq_ignore_ascii_case(".zip")&&!ext.eq_ignore_ascii_case(".fdb"){return None;}
    let bytes=stem.as_bytes();
    if bytes.len()<=16{return None;}
    let stamp=&stem[stem.len()-16..];
    let b=stamp.as_bytes();
    if b[0]!=b'-'||b[9]!=b'-'{return None;}
    if !b[1..9].iter().all(u8::is_ascii_digit)||!b[10..16].iter().all(u8::is_ascii_digit){return None;}
    let year:u32=stamp[1..5].parse().ok()?;
    let month:u32=stamp[5..7].parse().ok()?;
    let day:u32=stamp[7..9].parse().ok()?;
    let hour:u32=stamp[10..12].parse().ok()?;
    let minute:u32=stamp[12..14].parse().ok()?;
    let second:u32=stamp[14..16].parse().ok()?;
    let leap=year%4==0&&(year%100!=0||year%400==0);
    let day_limit=match month{2=>if leap{29}else{28},4|6|9|11=>30,1|3|5|7|8|10|12=>31,_=>0};
    if year==0||day==0||day>day_limit||hour>23||minute>59||second>59{return None;}
    Some(stamp[1..].to_owned())
}
struct BackupCandidate{
    path:PathBuf,
    name:String,
    embedded:Option<String>,
    modified:SystemTime,
}
fn choose_latest_backup(mut candidates:Vec<BackupCandidate>)->Option<PathBuf>{
    candidates.sort_by(|a,b|{
        match (&a.embedded,&b.embedded){
            (Some(x),Some(y))=>x.cmp(y).then_with(||a.name.cmp(&b.name)),
            (Some(_),None)=>std::cmp::Ordering::Greater,
            (None,Some(_))=>std::cmp::Ordering::Less,
            (None,None)=>a.modified.cmp(&b.modified).then_with(||a.name.cmp(&b.name)),
        }
    });
    candidates.pop().map(|candidate|candidate.path)
}
fn latest_backup_in_folder(folder:&Path)->Res<PathBuf>{
    let entries=fs::read_dir(folder)
        .map_err(|e|invalid(format!("could not read default folder {}: {e}",folder.display())))?;
    let mut candidates=Vec::new();
    for entry in entries.flatten(){
        let path=entry.path();
        let Ok(metadata)=fs::metadata(&path)else{continue};
        if !metadata.is_file(){continue;}
        let name=entry.file_name().to_string_lossy().into_owned();
        let lower=name.to_ascii_lowercase();
        if lower.contains(".tmp-")||lower.starts_with(".tmp-"){continue;}
        if !lower.ends_with(".zip")&&!lower.ends_with(".fdb"){continue;}
        candidates.push(BackupCandidate{
            embedded:embedded_backup_timestamp(&name),
            modified:metadata.modified().unwrap_or(UNIX_EPOCH),
            path,
            name,
        });
    }
    choose_latest_backup(candidates)
        .ok_or_else(||invalid(format!("no ZIP or FDB backup found in folder {}",folder.display())))
}
fn resolve_input_path(input:&Path)->Res<PathBuf>{
    reject_url(input)?;
    if input.is_dir(){
        latest_backup_in_folder(input)
    }else{
        Ok(input.to_path_buf())
    }
}
const PAGE: usize = 8192;
const HREL: u16 = 133;
const PREL: u16 = 134;
const POINTS: usize = 360;
const MAX_RECORDS: usize = 1_000_000;
const HEADER_REST: &str = "UTCOffsetHours_Applied,ProcessID,ProcessDataID,RefValue,2Sigma,Min,Max,Scaling,Count,XAverage,ProfileData_Raw,Min_Calc,Max_Calc,Range_Calc,ProfileMean_Calc,Sigma_Pop_Calc,TwoSigma_Abs_Calc,TwoSigma_PctOfMean_Calc";

type Res<T> = io::Result<T>;
fn invalid(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}
fn u16le(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn is_our_ods(p: &[u8]) -> bool {
    p.first() == Some(&1) && u16le(p,16)==Some(8192) &&
        u16le(p,18)==Some(0x800b) && u16le(p,62)==Some(1)
}
fn record_unpack(bytes: &[u8]) -> Res<Vec<u8>> {
    const LIMIT: usize = 32_768;
    let (mut at, mut out) = (0, Vec::with_capacity(20_000));
    while at < bytes.len() {
        let n = bytes[at] as i8;
        at += 1;
        if n > 0 {
            let count = n as usize;
            if out.len() + count > LIMIT { return Err(invalid("record exceeds decoded bound")); }
            out.extend_from_slice(bytes.get(at..at+count).ok_or_else(||invalid("truncated record literal"))?);
            at += count;
        } else if n < 0 {
            let count = (-(n as i16)) as usize;
            if out.len() + count > LIMIT { return Err(invalid("record exceeds decoded bound")); }
            let value = *bytes.get(at).ok_or_else(||invalid("truncated record run"))?;
            out.resize(out.len()+count,value);
            at += 1;
        }
    }
    Ok(out)
}
#[derive(Clone, Copy, Debug)]
struct Stats {
    min: i64, max: i64, mean: f64, sigma: f64,
}
struct Profile {
    stats: Stats,
    native: [String; 7],
    packed: String,
    points: Vec<i64>,
}
fn parse_profile(bytes: &[u8]) -> Res<(Stats,Vec<i64>)> {
    let s=std::str::from_utf8(bytes).map_err(|_|invalid("unsupported profile text"))?;
    let mut t=s.split(',');
    if t.next()!=Some("A") || t.next()!=Some("100") {return Err(invalid("not a supported A,100 profile"));}
    let mut cur=0_i64;
    let mut points=Vec::with_capacity(POINTS);
    let (mut min,mut max,mut sum,mut squares)=(i64::MAX,i64::MIN,0_i128,0_i128);
    for index in 0..POINTS {
        let tok=t.next().ok_or_else(||invalid("profile point missing"))?;
        let delta=if tok.is_empty() && index>0 {0}
                  else {tok.parse::<i64>().map_err(|_|invalid("invalid profile coefficient"))?};
        cur=cur.checked_add(delta).ok_or_else(||invalid("point overflow"))?;
        if !(-1_000_000_000..=1_000_000_000).contains(&cur) {return Err(invalid("point outside supported numeric bound"));}
        points.push(cur);
        min=min.min(cur);max=max.max(cur);
        let x=i128::from(cur);sum+=x;squares+=x*x;
    }
    if t.next().is_some(){return Err(invalid("extra profile point"));}
    let n=POINTS as i128;
    // Exact hundredths for accumulation. Convert only after the population variance numerator is formed.
    let sigma=((n*squares-sum*sum) as f64).sqrt()/(n as f64*100.0);
    Ok((Stats{min,max,mean:sum as f64/(n as f64*100.0),sigma},points))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Scan { days: u32, ticks: u32, process: u32 }
fn utc_label(offset:i32)->String{format!("UTC{offset:+}")}
fn time_text(days: u32,ticks: u32,offset:i32)->String{
    let all=i64::from(ticks)+i64::from(offset)*36_000_000;
    let z=i64::from(days)+all.div_euclid(864_000_000)-40587+719468;
    let ticks=all.rem_euclid(864_000_000) as u32;
    let era=z.div_euclid(146097);
    let doe=z-era*146097;
    let yoe=(doe-doe/1460+doe/36524-doe/146096)/365;
    let doy=doe-(365*yoe+yoe/4-yoe/100);
    let mp=(5*doy+2)/153;
    let d=doy-(153*mp+2)/5+1;
    let m=mp+if mp<10{3}else{-9};
    let y=yoe+era*400+if m<=2{1}else{0};
    let seconds=ticks/10000;
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{:04}", seconds/3600, (seconds/60)%60,seconds%60,ticks%10000)
}
/// Breakdown of skipped records. 0.18 reported only a single total, so a
/// changed POS2000 layout could silently drop rows. 0.19 keeps the total
/// (for byte-identical stdout line 1) and adds this breakdown on stderr.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct OmitReasons {
    non_primary:usize,
    header_out_of_range:usize,
    header_process_other:usize,
    profile_format:usize,
}
impl OmitReasons {
    fn total(self)->usize { self.non_primary+self.header_out_of_range+self.header_process_other+self.profile_format }
}
struct Snapshot {
    headers:BTreeMap<u32,Scan>,
    profiles:BTreeMap<u32,Profile>,
    omitted:usize,
    missing_links:usize,
    omit_reasons:OmitReasons,
}
fn find_sub(hay: &[u8], n: &[u8])->bool { hay.windows(n.len()).any(|w| w==n) }
fn read_db(input:&Path)->Res<Snapshot>{
    let file=File::open(input)?;
    let before=file.metadata()?;
    let size=before.len();
    if !before.is_file() || size < PAGE as u64 || size%(PAGE as u64)!=0 || size>8*1024*1024*1024 {
        return Err(invalid("input must be a complete backup file with a page-aligned size (maximum 8 GiB)"));
    }
    let total=size/PAGE as u64;
    let mut br=BufReader::with_capacity(256*1024,file);
    let mut p=[0_u8;PAGE];
    br.read_exact(&mut p)?;
    if !is_our_ods(&p) {return Err(invalid("only the verified ODS 11.1 / 8192-byte layout is supported"));}
    let mut ptr=BTreeSet::new();
    let(mut head_sig,mut profile_sig)=(false,false);
    for page_no in 1..total{
        br.read_exact(&mut p)?;
        if p[0]==4{
            let rel=u16le(&p,26).ok_or_else(||invalid(format!("pointer page {page_no}: missing relation id")))?;
            if rel!=HREL && rel!=PREL{continue;}
            let n=u16le(&p,24).ok_or_else(||invalid(format!("pointer page {page_no}: missing slot count")))? as usize;
            if n>(PAGE-32)/4{return Err(invalid(format!("pointer page {page_no}: invalid slot count")));}
            for j in 0..n{
                let pg=u32le(&p,32+j*4).ok_or_else(||invalid(format!("pointer page {page_no}: missing data-page reference {j}")))?;
                if pg==0{continue;}
                if u64::from(pg)>=total || !ptr.insert((pg,rel)) {
                    return Err(invalid(format!("pointer page {page_no}: invalid or duplicate data-page reference {pg} (relation {rel})")));
                }
            }
        } else if p[0]==5 && u16le(&p,20)==Some(5){
            head_sig|=find_sub(&p,b"T_PROCESSDATA") && find_sub(&p,b"XDATETIME") && find_sub(&p,b"PROCESSDATAID");
            profile_sig|=find_sub(&p,b"T_PROFILE") && find_sub(&p,b"PROFILEDATA") && find_sub(&p,b"XCOUNT");
        }
    }
    if !(head_sig&&profile_sig){return Err(invalid("POS2000 table name signatures not found"));}
    let mut result=Snapshot{headers:BTreeMap::new(),profiles:BTreeMap::new(),omitted:0,missing_links:0,omit_reasons:OmitReasons::default()};
    for (pg,rel) in ptr{
        br.seek(SeekFrom::Start(u64::from(pg)*PAGE as u64))?;
        br.read_exact(&mut p)?;
        if p[0]!=5 || u16le(&p,20)!=Some(rel){return Err(invalid(format!("data page {pg}: table does not match its pointer (relation {rel})")));}
        let n=u16le(&p,22).ok_or_else(||invalid(format!("data page {pg}: missing row count")))? as usize;
        if n>(PAGE-24)/4{return Err(invalid(format!("data page {pg}: invalid row count")));}
        for j in 0..n{
            let at=u16le(&p,24+j*4).ok_or_else(||invalid(format!("data page {pg}: missing record offset {j}")))? as usize;
            let len=u16le(&p,26+j*4).ok_or_else(||invalid(format!("data page {pg}: missing record length {j}")))? as usize;
            if at==0 && len==0 {continue;}
            if at<24+n*4 || len<13 || at+len>PAGE{return Err(invalid(format!("data page {pg} record {j}: record outside page bounds")));}
            let d=&p[at..at+len];
            // Only plain primary records of the verified layout. This is not a transaction visibility engine.
            if u16le(d,10)!=Some(0) || d[12]!=1 || u32le(d,4)!=Some(0) || u16le(d,8)!=Some(0){
                result.omitted+=1;result.omit_reasons.non_primary+=1;continue;
            }
            let r=record_unpack(&d[13..])?;
            if rel==HREL{
                let id=u32le(&r,4).ok_or_else(||invalid("truncated ProcessDataID"))?;
                let days=u32le(&r,16).ok_or_else(||invalid("missing scan date"))?;
                let ticks=u32le(&r,20).ok_or_else(||invalid("missing scan time"))?;
                let process=u32le(&r,24).ok_or_else(||invalid("missing ProcessID"))?;
                if !matches!(process,3|5){result.omitted+=1;result.omit_reasons.header_process_other+=1;continue;}
                if !(55000..=65000).contains(&days)||ticks>=864_000_000{result.omitted+=1;result.omit_reasons.header_out_of_range+=1;continue;}
                if id==0||result.headers.insert(id,Scan{days,ticks,process}).is_some(){
                    return Err(invalid(format!("duplicate or missing ProcessDataID {id} (data page {pg}, record {j})")));
                }
            } else {
                if r.len()<16992{return Err(invalid(format!("data page {pg} record {j}: profile record too short ({} bytes, expected at least 16992 for the verified layout)",r.len())));}
                let npoint=u32le(&r,8).ok_or_else(||invalid("missing point count"))?;
                let nchar=u16le(&r,12).ok_or_else(||invalid("missing profile text length"))? as usize;
                let text=r.get(14..14+nchar).ok_or_else(||invalid("profile text out of range"))?;
                if npoint!=POINTS as u32 || !text.starts_with(b"A,100,"){
                    result.omitted+=1;result.omit_reasons.profile_format+=1;continue;
                }
                let key=u32le(&r,16988).ok_or_else(||invalid("unrecognized profile table format"))?;
                let (stats, points)=parse_profile(text)?;
                let native=[
                    native_fixed(&r,3,16400)?,native_fixed(&r,8,16440)?,
                    native_fixed(&r,6,16424)?,native_fixed(&r,7,16432)?,
                    native_int(&r,13,16984)?,native_int(&r,1,8)?,
                    native_fixed(&r,5,16416)?,
                ];
                let packed=std::str::from_utf8(text).map_err(|_|invalid("profile encoding"))?.to_owned();
                if key==0||result.profiles.insert(key,Profile{stats,native,packed,points}).is_some(){
                    return Err(invalid(format!("duplicate or missing profile parent {key} (data page {pg}, record {j})")));
                }
            }
            if result.headers.len()>MAX_RECORDS || result.profiles.len()>MAX_RECORDS {
                return Err(invalid("row limit exceeded"));
            }
        }
    }
    let after=br.get_ref().metadata()?;
    if after.len()!=size || before.modified()?!=after.modified()? {
        return Err(invalid("input changed while reading; use a finished backup"));
    }
    debug_assert_eq!(result.omitted,result.omit_reasons.total());
    if result.omitted!=result.omit_reasons.total(){
        return Err(invalid("internal omission accounting mismatch"));
    }
    result.missing_links=result.profiles.keys().filter(|p|!result.headers.contains_key(p)).count();
    Ok(result)
}
fn scaled(x:i64,places:u32)->String{
    let n=i128::from(x).abs();
    let d=10_i128.pow(places);
    format!("{}{}.{:0width$}",if x<0{"-"}else{""},n/d,n%d,width=places as usize)
}
fn native_fixed(r:&[u8],field:usize,at:usize)->Res<String>{
    if r[field/8]&(1<<(field%8))!=0{return Ok(String::new());}
    let b=r.get(at..at+8).ok_or_else(||invalid("truncated numeric metadata"))?;
    let v=<[u8;8]>::try_from(b).map_err(|_|invalid("truncated numeric metadata"))?;
    Ok(scaled(i64::from_le_bytes(v),1))
}
fn native_int(r:&[u8],field:usize,at:usize)->Res<String>{
    if r[field/8]&(1<<(field%8))!=0{return Ok(String::new());}
    Ok((u32le(r,at).ok_or_else(||invalid("truncated integer metadata"))? as i32).to_string())
}
#[derive(Default)]
struct Span {from:Option<String>, until:Option<String>}
impl Span{
    fn contains(&self,t:&str)->bool{
        self.from.as_deref().map_or(true,|x|t>=x)&&self.until.as_deref().map_or(true,|x|t<x)
    }
    fn valid(&self)->bool{
        match (&self.from,&self.until){(Some(a),Some(b))=>a<b,_=>true}
    }
}
fn parse_bound(raw:&OsString)->Res<String>{
    let s=raw.to_str().filter(|x|x.is_ascii()).ok_or_else(||invalid("bad time bound"))?;
    let err=||invalid("use YYYY-MM-DD or YYYY-MM-DDTHH:MM:SS[.ffff] (adjusted clock, no zone suffix)");
    let b=s.as_bytes();
    if b.len()<10||b[4]!=b'-'||b[7]!=b'-'{return Err(err());}
    let n=|a:usize,e:usize|->Res<u32>{
        let d=b.get(a..e).ok_or_else(err)?;
        if !d.iter().all(u8::is_ascii_digit){return Err(err());}
        s[a..e].parse().map_err(|_|err())
    };
    let y=n(0,4)?;let m=n(5,7)?;let d=n(8,10)?;
    let leap=y%4==0&&(y%100!=0||y%400==0);
    let limit=match m{2=>if leap{29}else{28},4|6|9|11=>30,1|3|5|7|8|10|12=>31,_=>0};
    if y==0||d==0||d>limit{return Err(err());}
    if b.len()==10{return Ok(format!("{s} 00:00:00.0000"));}
    if b.len()<19||!matches!(b[10],b'T'|b' ')||b[13]!=b':'||b[16]!=b':'{return Err(err());}
    if n(11,13)?>23||n(14,16)?>59||n(17,19)?>59{return Err(err());}
    let frac=if b.len()==19{"0000".to_owned()}else{
        if !(21..=24).contains(&b.len())||b[19]!=b'.'||!b[20..].iter().all(u8::is_ascii_digit){return Err(err());}
        format!("{:0<4}",&s[20..])
    };
    Ok(format!("{} {}.{frac}",&s[..10],&s[11..19]))
}
fn chart_write(file:&File,rows:&[(Scan,u32,&Profile)],offset:i32,span:&Span,lang:Lang)->Res<()>{
    let template=include_str!("chart.html");
    let mut data=Vec::new();
    write!(data,"[")?;
    for (ix,(scan,id,p)) in rows.iter().enumerate(){
        if ix>0{write!(data,",")?;}
        let s=p.stats;
        write!(data,"[\"{}\",\"{}\",{},{},{},{:.6},[",time_text(scan.days,scan.ticks,0),
            time_text(scan.days,scan.ticks,offset),id,scaled(s.min,2),scaled(s.max,2),s.mean)?;
        for (j,v) in p.points.iter().enumerate(){if j>0{write!(data,",")?;}write!(data,"{v}")?;}
        write!(data,"]]")?;
    }
    write!(data,"]")?;
    let html=template.replace("__RELEASE_VERSION__",release_version()).replace("__PAGE_LANGUAGE__",lang.code()).replace("__PROFILE_ROWS__",&String::from_utf8(data).expect("rendered ASCII"))
        .replace("__OFFSET_HOURS__",&offset.to_string())
        .replace("__FROM_BOUND__",&format!("\"{}\"",span.from.as_deref().unwrap_or("")))
        .replace("__UNTIL_BOUND__",&format!("\"{}\"",span.until.as_deref().unwrap_or("")));
    let mut buf=BufWriter::new(file);buf.write_all(html.as_bytes())?;buf.flush()?;file.sync_all()
}
fn remove_ours(p:&Path,e:io::Error)->io::Error{
    if let Err(clean)=fs::remove_file(p){io::Error::new(e.kind(),format!("{e}; could not remove partial output: {clean}"))}else{e}
}
const MAX_ZIP_BYTES:u64=2*1024*1024*1024;
struct TempFdb{dir:PathBuf, path:PathBuf}
impl Drop for TempFdb {
    fn drop(&mut self){
        match fs::remove_file(&self.path){
            Ok(())=>(),
            Err(e) if e.kind()==io::ErrorKind::NotFound=>(),
            Err(e)=>eprintln!("Warning: could not remove temporary FDB: {e}"),
        }
        if let Err(e)=fs::remove_dir(&self.dir){eprintln!("Warning: could not remove temporary directory: {e}");}
    }
}
fn temp_fdb()->Res<TempFdb>{
    let root=env::temp_dir();
    let time=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|invalid("clock is before epoch"))?.as_nanos();
    for try_n in 0..100{
        let dir=root.join(format!("pos-fdb-stats-{}-{time}-{try_n}",std::process::id()));
        let builder=fs::DirBuilder::new();
        #[cfg(unix)]
        let builder={
            use std::os::unix::fs::DirBuilderExt;
            let mut b=builder;
            b.mode(0o700);
            b
        };
        match builder.create(&dir){
            Ok(())=>return Ok(TempFdb{path:dir.join("local.fdb"),dir}),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e),
        }
    }
    Err(invalid("could not reserve private temporary directory"))
}
fn is_fdb_member(name:&str)->bool{
    let raw=name.as_bytes();
    raw.len()>4 && raw[raw.len()-4..].eq_ignore_ascii_case(b".fdb")
}
fn is_zip_member(name:&str)->bool{
    let raw=name.as_bytes();
    raw.len()>4 && raw[raw.len()-4..].eq_ignore_ascii_case(b".zip")
}
fn unzip_fdb(path:&Path)->Res<TempFdb>{
    let source=File::open(path)?;
    let old=source.metadata()?;
    if !old.is_file()||old.len()>MAX_ZIP_BYTES{return Err(invalid("ZIP must be a file of at most 2 GiB"));}
    let mut ar=zip::ZipArchive::new(BufReader::new(&source))
        .map_err(|e|invalid(format!("invalid or unsupported ZIP: {e}")))?;
    if ar.len()==0||ar.len()>64{return Err(invalid("ZIP must contain 1 to 64 entries with exactly one .fdb file"));}
    let mut choice=None;
    let mut has_zip_member=false;
    for n in 0..ar.len(){
        let ent=ar.by_index_raw(n).map_err(|e|invalid(format!("invalid ZIP member: {e}")))?;
        let name=ent.name().map_err(|e|invalid(format!("invalid ZIP name: {e}")))?;
        if is_zip_member(&name){has_zip_member=true;}
        if !is_fdb_member(&name){continue;}
        if choice.is_some(){return Err(invalid("ZIP contains more than one .fdb file"));}
        if !ent.is_file()||ent.is_symlink()||ent.enclosed_name().is_none(){
            return Err(invalid("invalid .fdb member name or entry type"));
        }
        if ent.encrypted(){return Err(invalid("encrypted ZIP members are not supported"));}
        if !matches!(ent.compression(),zip::CompressionMethod::Stored|zip::CompressionMethod::Deflated){
            return Err(invalid("only Stored or Deflate ZIP compression is supported"));
        }
        let len=ent.size();
        if len<PAGE as u64||len%(PAGE as u64)!=0||len>MAX_ZIP_BYTES{
            return Err(invalid("FDB member size is invalid or exceeds 2 GiB"));
        }
        choice=Some((n,len));
    }
    let (n,len)=match choice{
        Some(choice)=>choice,
        None if has_zip_member=>return Err(invalid("nested ZIP (compressed twice) is not read directly; unzip one level, or select the original .fdb / a ZIP containing exactly one .fdb")),
        None=>return Err(invalid("ZIP has no .fdb member; CPD is not supported here")),
    };
    let mut entry=ar.by_index(n).map_err(|e|invalid(format!("unreadable FDB member: {e}")))?;
    let tmp=temp_fdb()?;
    {
        let fh=OpenOptions::new().write(true).create_new(true).open(&tmp.path)?;
        let mut dst=BufWriter::with_capacity(256*1024,fh);
        // Reading through EOF invokes the ZIP reader's CRC validation.
        let written=io::copy(&mut (&mut entry).take(len+1),&mut dst)?;
        if written!=len{return Err(invalid("ZIP member content does not match its declared size"));}
        dst.flush()?;
    }
    let after=source.metadata()?;
    if old.len()!=after.len()||old.modified()?!=after.modified()?{
        return Err(invalid("input ZIP changed while reading; use a finished backup"));
    }
    Ok(tmp)
}
fn export(input:&Path, output:&Path,offset:i32,span:&Span,chart:Option<&Path>,lang:Lang)->Res<usize>{
    if !span.valid(){return Err(invalid("--from must be earlier than --until"));}
    if let Some(p)=chart{
        reject_nonlocal(p)?;
        if !p.extension().and_then(|x|x.to_str()).unwrap_or("").eq_ignore_ascii_case("html"){
            return Err(invalid("--chart must be a new .html path"));
        }
        if p.try_exists()?{return Err(io::Error::new(io::ErrorKind::AlreadyExists,"refusing to overwrite chart"));}
    }
    let ext=input.extension().and_then(|x|x.to_str()).unwrap_or("");
    let zipped=ext.eq_ignore_ascii_case("zip");
    if !zipped&&!ext.eq_ignore_ascii_case("fdb") {
        return Err(invalid("input must be a .fdb backup or a .zip containing one .fdb"));
    }
    if !output.extension().and_then(|x|x.to_str()).unwrap_or("").eq_ignore_ascii_case("csv") {
        return Err(invalid("output extension must be .csv"));
    }
    reject_url(input)?;
    reject_nonlocal(output)?;
    if output.try_exists()?{return Err(io::Error::new(io::ErrorKind::AlreadyExists,"refusing to overwrite output"));}
    let unpacked=if zipped{Some(unzip_fdb(input)?)}else{None};
    let db=read_db(unpacked.as_ref().map_or(input,|tmp|tmp.path.as_path()))?;
    drop(unpacked);
    let mut rows:Vec<(Scan,u32,&Profile)>=db.profiles.iter()
        .filter_map(|(id,p)|db.headers.get(id).filter(|h|h.process==3&&span.contains(&time_text(h.days,h.ticks,offset))).map(|h|(*h,*id,p))).collect();
    if chart.is_some()&&rows.len()>5000{return Err(invalid("chart exceeds 5000 scans; choose a shorter time window"));}
    rows.sort_unstable_by_key(|(h,id,_)|(h.days,h.ticks,*id));
    let fp=OpenOptions::new().write(true).create_new(true).open(output)?;
    let result=(||->Res<()> {
        let mut out=BufWriter::new(fp);
        out.write_all(&[0xef,0xbb,0xbf])?;
        write!(out,"DateRaw_UTC+0,DateTime_{},{HEADER_REST}",utc_label(offset))?;
        for i in 1..=POINTS{write!(out,",P{i}")?;}
        write!(out,"\r\n")?;
        for (scan,id,p) in &rows {
            let s=p.stats;
            let two=2.0*s.sigma;
            let pct=if s.mean>0.0{format!("{:.6}",100.0*two/s.mean)}else{String::new()};
            write!(out,"{},{},{},{},{},",time_text(scan.days,scan.ticks,0),time_text(scan.days,scan.ticks,offset),offset,scan.process,id)?;
            for value in &p.native{write!(out,"{value},")?;}
            write!(out,"\"{}\",{},{},{},{:.6},{:.6},{:.6},{}",p.packed,scaled(s.min,2),scaled(s.max,2),
                scaled(s.max-s.min,2),s.mean,s.sigma,two,pct)?;
            for &point in &p.points {write!(out,",{}",scaled(point,2))?;}
            write!(out,"\r\n")?;
        }
        out.flush()?;
        out.get_ref().sync_all()
    })();
    if let Err(e)=result{
        return Err(remove_ours(output,e));
    }
    if let Some(p)=chart{
        let file=match OpenOptions::new().write(true).create_new(true).open(p){
            Ok(fp)=>fp,
            Err(e)=>return Err(remove_ours(output,e)),
        };
        if let Err(e)=chart_write(&file,&rows,offset,span,lang){
            drop(file);
            return Err(remove_ours(output,remove_ours(p,e)));
        }
    }
    println!("ID3_exported={} unjoined_profiles={} unsupported_records_skipped={}",rows.len(),db.missing_links,db.omitted);
    let o=db.omit_reasons;
    eprintln!("omitted_detail=non_primary={} header_out_of_range={} header_process_other={} profile_format={} layout=ODS-11.1/8192/HREL-133/PREL-134/A,100/360",o.non_primary,o.header_out_of_range,o.header_process_other,o.profile_format);
    Ok(rows.len())
}
fn reject_url(p:&Path)->Res<()>{
    if p.to_string_lossy().contains("://"){
        return Err(invalid("only file and SMB folder paths are accepted"));
    }
    Ok(())
}
fn reject_nonlocal(p:&Path)->Res<()>{
    let text=p.to_string_lossy();
    if text.starts_with("\\\\")||text.starts_with("//")||text.contains("://"){
        return Err(invalid("only local files are accepted"));
    }
    Ok(())
}
fn offset_value(raw:&OsString)->Res<i32>{
    let n=raw.to_str().and_then(|v|v.parse::<i32>().ok()).ok_or_else(||invalid("offset must be an integer"))?;
    if !(-14..=14).contains(&n){return Err(invalid("UTC offset must be -14 to +14 hours"));}
    Ok(n)
}
const USAGE:&str="pos-fdb-stats [--utc-offset-hours N] [--from TIME] [--until TIME] [--chart NEW.html] [--language zh-TW|en|de] <completed-backup.fdb-or.zip-or-folder> <new-output.csv>\nIf the input is a folder (local or SMB UNC), the latest ZIP or FDB backup in that folder is read. Source timestamps are UTC+0. Filter uses configured UTC+X (default UTC+8); --from inclusive, --until exclusive. Dates mean 00:00:00.";
fn run(args:Vec<OsString>)->Res<()>{
    if args.len()==1 && args[0]=="--version"{println!("POS2000 FDB Stats {}",release_version());return Ok(());}
    if args.len()==1 && (args[0]=="--help" || args[0]=="-h"){println!("{USAGE}");return Ok(());}
    let mut pos=Vec::new();let mut it=args.into_iter();
    let(mut off,mut span,mut chart,mut lang)=(None,Span::default(),None,None);
    while let Some(a)=it.next(){
        let v=match a.to_str(){
            Some("--utc-offset-hours"|"--from"|"--until"|"--chart"|"--language")=>it.next().ok_or_else(||invalid("missing option value"))?,
            Some(x) if x.starts_with("--")=>return Err(invalid("unknown option")),
            _=>{pos.push(PathBuf::from(a));continue;}
        };
        match a.to_str(){
            Some("--utc-offset-hours") if off.is_none()=>off=Some(offset_value(&v)?),
            Some("--from") if span.from.is_none()=>span.from=Some(parse_bound(&v)?),
            Some("--until") if span.until.is_none()=>span.until=Some(parse_bound(&v)?),
            Some("--chart") if chart.is_none()=>chart=Some(PathBuf::from(v)),
            Some("--language") if lang.is_none()=>lang=Some(Lang::parse(v.to_str().unwrap_or(""))?),
            _=>return Err(invalid("option repeated")),
        }
    }
    if pos.len()!=2{return Err(invalid(USAGE));}
    let input=resolve_input_path(&pos[0])?;
    if input!=pos[0]{
        let kind=if input.extension().and_then(|x|x.to_str()).unwrap_or("").eq_ignore_ascii_case("fdb"){"raw FDB"}else{"ZIP containing one FDB"};
        println!("Latest backup selected: {} ({kind})",input.display());
    }
    export(&input,&pos[1],off.unwrap_or(8),&span,chart.as_deref(),lang.unwrap_or_default())?;
    Ok(())
}
#[cfg(any(windows,test))]
struct UiRequest {
    input:PathBuf, output:PathBuf, span:Span, offset:i32, chart:Option<PathBuf>, lang:Lang
}
#[cfg(any(windows,test))]
impl UiRequest {
    fn new(input:PathBuf,output:PathBuf,start:Option<String>,end:Option<String>,offset:&str,plot:bool)->Res<Self>{
        if input.as_os_str().is_empty(){return Err(invalid("請先選擇 FDB 或 ZIP 備份。"));}
        if output.as_os_str().is_empty(){return Err(invalid("請選擇 CSV 儲存位置。"));}
        let offset=offset_value(&OsString::from(offset.trim())).map_err(|_|invalid("時間偏移請輸入 -14 到 +14 的整數小時。"))?;
        let parse=|v:Option<String>|v.map(|x|parse_bound(&OsString::from(x))).transpose()
            .map_err(|_|invalid("時間格式請用 HH:MM:SS，例如 08:30:00。"));
        let span=Span{from:parse(start)?,until:parse(end)?};
        if !span.valid(){return Err(invalid("起始時間必須早於結束時間。"));}
        let chart=if plot{Some(output.with_extension("html"))}else{None};
        Ok(Self{input,output,span,offset,chart,lang:Lang::Zh})
    }
    #[cfg(windows)]
    fn with_language(mut self,lang:Lang)->Self{
        self.lang=lang;
        if self.chart.is_some(){self.chart=Some(lang.chart_path(&self.input,&self.output));}
        self
    }
    fn execute(&self)->Res<usize>{
        let input=resolve_input_path(&self.input)?;
        export(&input,&self.output,self.offset,&self.span,self.chart.as_deref(),self.lang)
    }
}
fn main(){
    let args:Vec<OsString>=env::args_os().skip(1).collect();
    #[cfg(windows)]
    if args.is_empty() {
        gui::show();
        return;
    } else {
        unsafe{windows_sys::Win32::System::Console::AttachConsole(u32::MAX);}
    }
    if let Err(e)=run(args){
        eprintln!("Export stopped: {e}");
        std::process::exit(1);
    }
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test] fn release_version_matches_package(){
    let expected=PACKAGE_VERSION.strip_suffix(".0").unwrap_or(PACKAGE_VERSION);
    assert_eq!(release_version(),expected);
 }
 #[test] fn population_and_blank(){
    let raw=format!("A,100,0,200{}",",".repeat(358));
    let (s,points)=parse_profile(raw.as_bytes()).unwrap();
    assert_eq!((points[0],points[1],points[359]),(0,200,200));
    assert_eq!((s.min,s.max),(0,200));
    assert!((s.mean-2.0*359.0/360.0).abs()<1e-12);
    assert!((s.sigma-2.0*(359.0_f64).sqrt()/360.0).abs()<1e-12);
 }
 #[test] fn refuses_missing_extra_and_overflow(){
    assert!(parse_profile(b"A,100,1").is_err());
    assert!(parse_profile(format!("A,100,0{}",",".repeat(360)).as_bytes()).is_err());
    assert!(parse_profile(format!("A,100,{},1{}",i64::MAX,",".repeat(358)).as_bytes()).is_err());
    assert!(parse_profile(format!("A,100,{}",",".repeat(359)).as_bytes()).is_err());
 }
 #[test] fn epoch_and_precision(){
    assert_eq!(time_text(40587,0,0),"1970-01-01 00:00:00.0000");
    assert_eq!(time_text(61356,547710001,0),"2026-11-12 15:12:51.0001");
    assert_eq!(time_text(40586,863999999,0),"1969-12-31 23:59:59.9999");
 }
 #[test] fn offset_and_rollover(){
    assert_eq!([utc_label(-5),utc_label(0),utc_label(8)],["UTC-5","UTC+0","UTC+8"]);
    assert_eq!(time_text(40586,576000001,8),"1970-01-01 00:00:00.0001");
    assert_eq!(time_text(40587,0,-1),"1969-12-31 23:00:00.0000");
    assert_eq!(offset_value(&"+8".into()).unwrap(),8);
    assert!(offset_value(&"15".into()).is_err());
    assert_eq!(scaled(-1,1),"-0.1");
 }
 #[test] fn zip_member_suffix(){
    assert!(is_fdb_member("資料夾/Backup.FDB"));
    assert!(!is_fdb_member("backup.cpd"));
    assert!(!is_fdb_member("file.fdb/"));
    assert!(!is_fdb_member(".fdb"));
 }
 #[test] fn window_form_values(){
    let req=UiRequest::new("backup.zip".into(),"測厚.csv".into(),Some("2026-11-26T00:00:00".into()),Some("2026-11-28T00:00:00".into()),"8",true).unwrap();
    assert_eq!(req.input,PathBuf::from("backup.zip"));
    assert_eq!(req.output,PathBuf::from("測厚.csv"));
    assert_eq!(req.offset,8);
    assert_eq!(req.chart,Some("測厚.html".into()));
    assert!(req.span.contains("2026-11-27 12:00:00.0000"));
    assert!(!req.span.contains("2026-11-28 00:00:00.0000"));
    assert!(UiRequest::new("x.fdb".into(),"x.csv".into(),None,None,"0",false).unwrap().chart.is_none());
    assert!(UiRequest::new("x.fdb".into(),"x.csv".into(),None,None,"8:00",false).is_err());
    assert!(UiRequest::new("x.zip".into(),"".into(),None,None,"+8",true).is_err());
 }
 #[test] fn window_form_real_backup_workflow(){
    let source=match env::var_os("POS_FDB_TEST_BACKUP"){Some(x)=>PathBuf::from(x),None=>return};
    let compare=PathBuf::from(env::var_os("POS_FDB_TEST_BASELINE").expect("test CSV path"));
    let tmp=temp_fdb().unwrap();let out=tmp.dir.join("視窗方式.csv");
    let r=UiRequest::new(source,out.clone(),Some("2026-11-26T00:00:00".into()),
        Some("2026-11-28T00:00:00".into()),"8",true).unwrap();
    let chart=r.chart.as_ref().unwrap();
    assert_eq!(r.execute().unwrap(),964);
    let new=fs::read_to_string(&out).unwrap();
    let prior=fs::read_to_string(compare).unwrap();
    assert!(new.starts_with("\u{feff}DateRaw_UTC+0,DateTime_UTC+8,UTCOffsetHours_Applied,"));
    assert_eq!(new.replacen("DateRaw_UTC+0,DateTime_UTC+8","DateRaw_TimezoneUnresolved,DateTime_Adjusted",1),prior);
    let html=fs::read_to_string(chart).unwrap();
    assert!(html.contains(&format!(r#"name="generator" content="POS2000 FDB Stats {}""#,release_version())));
    assert!(html.contains("let lang=\"zh-TW\";")&&html.contains("const data=[[")&&html.contains("2026-11-28 00:00:00.0000"));
    assert!(r.execute().is_err());
    fs::remove_file(out).unwrap();fs::remove_file(chart).unwrap();
 }
 #[test] fn time_bounds(){
    let f=|s:&str|parse_bound(&s.into());
    assert_eq!(f("2024-02-29").unwrap(),"2024-02-29 00:00:00.0000");
    assert_eq!(f("2026-12-31T23:59:59.1").unwrap(),"2026-12-31 23:59:59.1000");
    for invalid in ["2026-02-29","2026-01-01T24:00:00","2026-01-01T00:00:00Z","2026-01-01T00:00:00.","2026-01-01T00:00:00.12345"]{assert!(f(invalid).is_err());}
    let s=Span{from:Some(f("2026-11-26").unwrap()),until:Some(f("2026-11-27").unwrap())};
    assert!(s.valid()&&s.contains("2026-11-26 00:00:00.0000"));
    assert!(!s.contains("2026-11-27 00:00:00.0000"));
 }
 #[test] fn rle_bounds(){
    assert_eq!(record_unpack(&[3,1,2,3,253,7,0]).unwrap(),[1,2,3,7,7,7]);
    assert!(record_unpack(&[2,1]).is_err());
    assert!(record_unpack(&[255]).is_err());
    let b:Vec<u8>=[128,0].repeat(257);
    assert!(record_unpack(&b).is_err());
 }
 #[test] fn rejects_other_ods(){
    let p=[0_u8;PAGE];assert!(!is_our_ods(&p));
 }
 #[test] fn latest_backup_pattern_timestamp_beats_mtime(){
    let older_pattern_newer_mtime=BackupCandidate{
        path:"Backup-20261211-090000.zip".into(),
        name:"Backup-20261211-090000.zip".into(),
        embedded:embedded_backup_timestamp("Backup-20261211-090000.zip"),
        modified:UNIX_EPOCH+std::time::Duration::from_secs(200),
    };
    let newer_pattern_older_mtime=BackupCandidate{
        path:"Backup-20261212-090000.zip".into(),
        name:"Backup-20261212-090000.zip".into(),
        embedded:embedded_backup_timestamp("Backup-20261212-090000.zip"),
        modified:UNIX_EPOCH+std::time::Duration::from_secs(100),
    };
    assert_eq!(choose_latest_backup(vec![older_pattern_newer_mtime,newer_pattern_older_mtime]),
        Some(PathBuf::from("Backup-20261212-090000.zip")));
    assert_eq!(embedded_backup_timestamp("Backup-20261312-090000.zip"),None);
    assert_eq!(embedded_backup_timestamp("Backup-20261212-246000.zip"),None);
 }
 #[test] fn latest_backup_mtime_fallback_and_filename_tiebreak(){
    let candidate=|name:&str,secs:u64|BackupCandidate{
        path:name.into(),name:name.into(),embedded:embedded_backup_timestamp(name),
        modified:UNIX_EPOCH+std::time::Duration::from_secs(secs),
    };
    assert_eq!(choose_latest_backup(vec![candidate("a.zip",100),candidate("b.zip",200)]),
        Some(PathBuf::from("b.zip")));
    assert_eq!(choose_latest_backup(vec![candidate("a.zip",100),candidate("b.zip",100)]),
        Some(PathBuf::from("b.zip")));
 }
 #[test] fn latest_backup_folder_ignores_tmp_other_ext_and_directories(){
    let tmp=temp_fdb().unwrap();
    fs::write(tmp.dir.join("Backup-20261211-090000.zip"),b"old").unwrap();
    fs::write(tmp.dir.join("Backup-20261212-090000.ZIP"),b"new").unwrap();
    fs::write(tmp.dir.join("Backup-20261213-090000.zip.tmp-123"),b"partial").unwrap();
    fs::write(tmp.dir.join("Backup-20261214-090000.txt"),b"not backup").unwrap();
    fs::create_dir(tmp.dir.join("Backup-20261215-090000.zip")).unwrap();
    fs::create_dir(tmp.dir.join("Backup-20261216-090000.fdb")).unwrap();
    assert_eq!(latest_backup_in_folder(&tmp.dir).unwrap(),
        tmp.dir.join("Backup-20261212-090000.ZIP"));
    assert_eq!(resolve_input_path(&tmp.dir).unwrap(),
        tmp.dir.join("Backup-20261212-090000.ZIP"));
    // A newer raw .fdb beats the older ZIP, and vice versa.
    fs::write(tmp.dir.join("Backup-20261217-090000.FDB"),b"raw newer").unwrap();
    assert_eq!(latest_backup_in_folder(&tmp.dir).unwrap(),
        tmp.dir.join("Backup-20261217-090000.FDB"));
    fs::write(tmp.dir.join("Backup-20261218-090000.zip"),b"zip newest").unwrap();
    assert_eq!(resolve_input_path(&tmp.dir).unwrap(),
        tmp.dir.join("Backup-20261218-090000.zip"));
    let empty=temp_fdb().unwrap();
    assert!(latest_backup_in_folder(&empty.dir).is_err());
 }
 #[test] fn latest_backup_mixed_extensions_pattern_and_mtime(){
    let candidate=|name:&str,secs:u64|BackupCandidate{
        path:name.into(),name:name.into(),embedded:embedded_backup_timestamp(name),
        modified:UNIX_EPOCH+std::time::Duration::from_secs(secs),
    };
    // Embedded timestamp wins across extensions, regardless of mtime.
    assert_eq!(choose_latest_backup(vec![
        candidate("Backup-20261212-090000.zip",100),
        candidate("Backup-20261211-090000.fdb",999)]),
        Some(PathBuf::from("Backup-20261212-090000.zip")));
    assert_eq!(choose_latest_backup(vec![
        candidate("Backup-20261212-090000.fdb",100),
        candidate("Backup-20261211-090000.zip",999)]),
        Some(PathBuf::from("Backup-20261212-090000.fdb")));
    // No pattern: mtime decides across extensions.
    assert_eq!(choose_latest_backup(vec![candidate("a.zip",100),candidate("b.fdb",200)]),
        Some(PathBuf::from("b.fdb")));
    assert_eq!(choose_latest_backup(vec![candidate("a.fdb",100),candidate("b.zip",200)]),
        Some(PathBuf::from("b.zip")));
    assert_eq!(embedded_backup_timestamp("Backup-20261212-090000.fdb"),
        embedded_backup_timestamp("Backup-20261212-090000.zip"));
    assert_eq!(embedded_backup_timestamp("Backup-20261212-090000.txt"),None);
 }
 fn write_stored_zip(path:&Path,member:&str,bytes:&[u8]){
    let file=File::create(path).unwrap();
    let mut writer=zip::ZipWriter::new(file);
    let options=zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored);
    writer.start_file(member,options).unwrap();
    writer.write_all(bytes).unwrap();
    writer.finish().unwrap();
 }
 #[test] fn raw_fdb_and_once_zipped_fdb_both_export(){
    let tmp=temp_fdb().unwrap();
    let raw=fixture(&[(1001,61356,547710001,3)],&[(1001,profile_text(),360)]);
    let fdb=tmp.dir.join("Backup-20261212-090000.fdb");
    fs::write(&fdb,&raw).unwrap();
    let zipped=tmp.dir.join("Backup-20261212-100000.zip");
    write_stored_zip(&zipped,"Backup.fdb",&raw);
    let out_fdb=tmp.dir.join("from-fdb.csv");
    assert_eq!(export(&fdb,&out_fdb,8,&Span::default(),None,Lang::Zh).unwrap(),1);
    let out_zip=tmp.dir.join("from-zip.csv");
    assert_eq!(export(&zipped,&out_zip,8,&Span::default(),None,Lang::Zh).unwrap(),1);
    assert_eq!(fs::read(&out_fdb).unwrap(),fs::read(&out_zip).unwrap());
    // Directory input picks the newer ZIP here; removing it picks the raw FDB.
    assert_eq!(resolve_input_path(&tmp.dir).unwrap(),zipped);
    fs::remove_file(&zipped).unwrap();
    assert_eq!(resolve_input_path(&tmp.dir).unwrap(),fdb);
 }
 #[test] fn nested_zip_gets_clear_error(){
    let tmp=temp_fdb().unwrap();
    let inner=tmp.dir.join("inner.zip");
    write_stored_zip(&inner,"Backup.fdb",b"not a real fdb");
    let outer=tmp.dir.join("outer.zip");
    write_stored_zip(&outer,"inner.zip",&fs::read(&inner).unwrap());
    let e=match unzip_fdb(&outer){Err(e)=>e.to_string(),Ok(_)=>panic!("expected nested ZIP error")};
    assert!(e.contains("nested ZIP")&&e.contains("unzip one level"),"{e}");
    let out=tmp.dir.join("nested.csv");
    assert!(export(&outer,&out,8,&Span::default(),None,Lang::Zh).is_err());
    assert!(!out.exists());
 }
 #[test] fn default_folder_config_roundtrip_preserves_unc(){
    let tmp=temp_fdb().unwrap();
    let config=tmp.dir.join(CONFIG_FILE_NAME);
    fs::write(&config,"# keep this\r\nOther=value\r\n").unwrap();
    let unc=PathBuf::from(r"\\NAS\Share\POS2000");
    write_default_folder_to(&config,&unc).unwrap();
    assert_eq!(read_default_folder_from(&config),Some(unc));
    let text=fs::read_to_string(&config).unwrap();
    assert!(text.contains("# keep this")&&text.contains("Other=value"));
    assert!(text.contains(r"DefaultFolder=\\NAS\Share\POS2000"));
    assert_eq!(parse_default_folder_config("DefaultFolder = D:\\Backup\\Input\n"),
        Some(PathBuf::from(r"D:\Backup\Input")));
    assert_eq!(parse_default_folder_config("# none\nDefaultFolder=\n"),None);
 }
 // --- 0.19 synthetic fixture: a minimal valid ODS 11.1 file, built in-memory.
 // 0.18's real-backup test was env-gated and silently skipped without
 // POS_FDB_TEST_BACKUP; these tests exercise read_db/export with no
 // production data. Layout: p0 header, p1 signature, p2 ptr 133->p3,
 // p3 header data, p4 ptr 134->p5, p5 profile data.
 fn put_u16(b:&mut [u8],o:usize,v:u16){b[o..o+2].copy_from_slice(&v.to_le_bytes());}
 fn put_u32(b:&mut [u8],o:usize,v:u32){b[o..o+4].copy_from_slice(&v.to_le_bytes());}
 fn rle_encode(raw:&[u8])->Vec<u8>{
    // Firebird RLE: n>0 literal n bytes, n<0 repeat next byte -n times.
    // Long zero runs in a profile record must use runs, otherwise the
    // encoded record (17k literals) cannot fit in one 8192-byte page.
    let mut out=Vec::new();
    let mut i=0;
    while i<raw.len(){
        let mut run=1;
        while i+run<raw.len() && raw[i+run]==raw[i] && run<128{run+=1;}
        if run>=3{
            let mut left=run;
            while left>0{let c=left.min(128);out.push((-(c as i16)) as u8);out.push(raw[i]);left-=c;}
            i+=run;
        } else {
            let start=i;
            while i<raw.len(){
                let mut r2=1;
                while i+r2<raw.len() && raw[i+r2]==raw[i] && r2<128{r2+=1;}
                if r2>=3 || i-start>=127{break;}
                i+=1;
            }
            let lit=&raw[start..i];
            out.push(lit.len() as u8);out.extend_from_slice(lit);
        }
    }
    out
 }
 fn record_bytes(raw:&[u8])->Vec<u8>{
    let mut d=vec![0_u8;13];d[12]=1;d.extend_from_slice(&rle_encode(raw));d
 }
 fn data_page(rel:u16,recs:&[Vec<u8>])->[u8;PAGE]{
    let mut pg=[0_u8;PAGE];pg[0]=5;put_u16(&mut pg,20,rel);put_u16(&mut pg,22,recs.len() as u16);
    let mut at=24+recs.len()*4;
    for (j,r) in recs.iter().enumerate(){
        put_u16(&mut pg,24+j*4,at as u16);put_u16(&mut pg,26+j*4,r.len() as u16);
        pg[at..at+r.len()].copy_from_slice(r);at+=r.len();
    }
    pg
 }
 fn ptr_page(rel:u16,target:u32)->[u8;PAGE]{
    let mut pg=[0_u8;PAGE];pg[0]=4;put_u16(&mut pg,26,rel);put_u16(&mut pg,24,1);put_u32(&mut pg,32,target);pg
 }
 fn profile_text()->String{
    let mut s="A,100,100".to_owned();
    for _ in 0..359{s.push_str(",0");}
    s
 }
 fn fixture(headers:&[(u32,u32,u32,u32)],profiles:&[(u32,String,u32)])->Vec<u8>{
    let mut pages:Vec<[u8;PAGE]>=vec![[0_u8;PAGE];6];
    pages[0][0]=1;put_u16(&mut pages[0],16,8192);put_u16(&mut pages[0],18,0x800b);put_u16(&mut pages[0],62,1);
    pages[1][0]=5;put_u16(&mut pages[1],20,5);
    for (off,s) in [(100,b"T_PROCESSDATA".as_slice()),(130,b"XDATETIME"),(150,b"PROCESSDATAID"),(180,b"T_PROFILE"),(200,b"PROFILEDATA"),(220,b"XCOUNT")]{
        pages[1][off..off+s.len()].copy_from_slice(s);
    }
    pages[2]=ptr_page(HREL,3);pages[4]=ptr_page(PREL,5);
    let mut hrecs=Vec::new();
    for &(id,days,ticks,proc) in headers{
        let mut r=vec![0_u8;28];put_u32(&mut r,4,id);put_u32(&mut r,16,days);put_u32(&mut r,20,ticks);put_u32(&mut r,24,proc);
        hrecs.push(record_bytes(&r));
    }
    pages[3]=data_page(HREL,&hrecs);
    let mut precs=Vec::new();
    for &(key,ref text,npoint) in profiles{
        let mut r=vec![0_u8;16992];put_u32(&mut r,8,npoint);put_u16(&mut r,12,text.len() as u16);
        r[14..14+text.len()].copy_from_slice(text.as_bytes());put_u32(&mut r,16988,key);
        precs.push(record_bytes(&r));
    }
    pages[5]=data_page(PREL,&precs);
    let mut out=Vec::new();for pg in &pages{out.extend_from_slice(pg);}
    out
 }
 #[test] fn synthetic_fixture_exports_one_scan(){
    let tmp=temp_fdb().unwrap();
    fs::write(&tmp.path,fixture(&[(1001,61356,547710001,3)],&[(1001,profile_text(),360)])).unwrap();
    let db=read_db(&tmp.path).unwrap();
    assert_eq!((db.headers.len(),db.profiles.len(),db.omitted,db.missing_links),(1,1,0,0));
    assert_eq!(db.omit_reasons,OmitReasons::default());
    let out=tmp.dir.join("out.csv");
    assert_eq!(export(&tmp.path,&out,8,&Span::default(),None,Lang::Zh).unwrap(),1);
    let csv=fs::read_to_string(&out).unwrap();
    assert!(csv.starts_with("\u{feff}DateRaw_UTC+0,DateTime_UTC+8"));
    assert!(csv.contains("1001")&&csv.contains("2026-11-12 15:12:51.0001"));
    assert!(csv.contains(",1.00,")||csv.ends_with(",1.00\r\n")||csv.contains("1.00"));
 }
 #[test] fn synthetic_fixture_counts_other_process_as_omitted(){
    let tmp=temp_fdb().unwrap();
    fs::write(&tmp.path,fixture(&[(1001,61356,547710001,3),(1002,61356,547710001,9)],&[(1001,profile_text(),360)])).unwrap();
    let db=read_db(&tmp.path).unwrap();
    assert_eq!((db.headers.len(),db.omitted),(1,1));
    assert_eq!(db.omit_reasons.header_process_other,1);
    assert_eq!(db.omit_reasons.total(),db.omitted);
 }
 #[test] fn synthetic_fixture_duplicate_reports_location(){
    let tmp=temp_fdb().unwrap();
    fs::write(&tmp.path,fixture(&[(1001,61356,547710001,3),(1001,61356,547710001,3)],&[(1001,profile_text(),360)])).unwrap();
    let e=match read_db(&tmp.path){Err(e)=>e.to_string(),Ok(_)=>panic!("expected duplicate error")};
    assert!(e.contains("ProcessDataID 1001")&&e.contains("duplicate"),"{e}");
    assert!(e.contains("page 3"),"{e}");
 }
 #[test] fn synthetic_fixture_profile_format_omitted(){
    let tmp=temp_fdb().unwrap();
    fs::write(&tmp.path,fixture(&[(1001,61356,547710001,3)],&[(1001,profile_text(),359)])).unwrap();
    let db=read_db(&tmp.path).unwrap();
    assert_eq!((db.profiles.len(),db.omitted),(0,1));
    assert_eq!(db.omit_reasons.profile_format,1);
 }
 #[test] fn chart_html_is_ie11_safe_es5(){
    // The chart must render in Internet Explorer 11 on the Win7
    // machine: ES6 syntax kills the whole script at parse time.
    let html=include_str!("chart.html");
    for token in ["=>","const ","let ","Object.entries","Object.hasOwn","replaceChildren","onpointer","clamp(","display:grid","display:flex","focus-visible"]{
        assert!(!html.contains(token),"chart.html contains IE11-incompatible token: {token}");
    }
 }
}
