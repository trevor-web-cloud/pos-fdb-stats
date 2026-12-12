use super::{invalid, latest_backup_in_folder, read_default_folder, save_default_folder, Lang, UiRequest};
use std::{
    cell::RefCell, ffi::{OsStr, OsString}, io, mem::size_of, os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path,PathBuf}, ptr::{null, null_mut}, sync::mpsc::{self, Receiver, TryRecvError}, thread,
};
use windows_sys::Win32::{
    Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, SYSTEMTIME, WPARAM},
    Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT, HBRUSH},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{InitCommonControlsEx, DTM_GETSYSTEMTIME, DTM_SETFORMATW, DTM_SETSYSTEMTIME,
            DTS_SHOWNONE, GDT_NONE, GDT_VALID, ICC_DATE_CLASSES, INITCOMMONCONTROLSEX,
            Dialogs::{CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OPENFILENAMEW,
                OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST}},
        Input::KeyboardAndMouse::EnableWindow,
        Shell::ShellExecuteW,
        WindowsAndMessaging::*,
    },
};

const PICK_IN:usize=101;
const PICK_OUT:usize=102;
const RUN:usize=103;
const OPEN_RESULT:usize=104;
const LANGUAGE:usize=105;
const TIMER:usize=110;
const CHECKED:usize=1;
const GET_CHECK:u32=0x00F0;
const SET_CHECK:u32=0x00F1;
const LIMIT_TEXT:u32=0x00C5;

type Outcome=Result<(usize,PathBuf,Option<PathBuf>,i32),String>;
#[derive(Default)]
struct Widgets {
    src:HWND,dst:HWND,from_day:HWND,from_time:HWND,until_day:HWND,until_time:HWND,
    offset:HWND,chart:HWND,run:HWND,open:HWND,status:HWND,pick_in:HWND,pick_out:HWND,language:HWND,
    labels:Vec<(HWND,&'static str)>,
}
#[derive(Default)]
struct App{w:Widgets,receiver:Option<Receiver<Outcome>>,last_chart:Option<PathBuf>,lang:Lang,default_folder:Option<PathBuf>,preselected_latest:Option<PathBuf>,default_folder_unavailable:bool}
thread_local!{static APP:RefCell<App>=RefCell::new(App::default());}
fn caption(lang:Lang)->String{
    let name=lang.s("POS2000 膜厚備份匯出","POS2000 Thickness Backup Export","POS2000 Dickenexport aus Sicherung");
    format!("{name} {}",crate::release_version())
}
fn tr(lang:Lang,key:&str)->&str{match key{
    "POS2000 備份匯出   ｜   歷史膜厚輪廓"=>lang.s("POS2000 備份匯出   ｜   歷史膜厚輪廓","POS2000 backup export | Historical thickness","POS2000 Sicherungsexport | Historische Dicke"),
    "語言"=>lang.s("語言","Language","Sprache"),
    "① 選擇資料備份（.zip / .fdb）"=>lang.s("① 選擇資料備份（.zip / .fdb）","1. Choose a backup (.zip / .fdb)","1. Sicherung auswählen (.zip / .fdb)"),
    "選擇備份…"=>lang.s("選擇備份…","Choose backup…","Sicherung…"),
    "② 選擇 CSV 儲存位置"=>lang.s("② 選擇 CSV 儲存位置","2. Choose where to save the CSV","2. Speicherort für CSV auswählen"),
    "另存 CSV…"=>lang.s("另存 CSV…","Save CSV as…","CSV speichern…"),
    "③ 查詢區間（選填，使用下方 UTC+X）"=>lang.s("③ 查詢區間（選填，使用下方 UTC+X）","3. Query interval (optional; uses UTC+X below)","3. Abfragezeitraum (optional; UTC+X siehe unten)"),
    "起始（含）"=>lang.s("起始（含）","Start incl.","Beginn inkl."),
    "結束（不含）"=>lang.s("結束（不含）","End excl.","Ende exkl."),
    "日期未勾選就不限制該端。如要匯出整天，結束選隔日 00:00:00。"=>lang.s("日期未勾選就不限制該端。如要匯出整天，結束選隔日 00:00:00。","Unchecked dates are open-ended. For a whole day, end at midnight the next day.","Nicht gesetzte Daten sind offen. Für einen ganzen Tag endet der Zeitraum am Folgetag um 00:00."),
    "查詢 UTC+X（小時）"=>lang.s("查詢 UTC+X（小時）","UTC offset (hours)","UTC-Offset (Std.)"),
    "原始資料為 UTC+0；台灣時間填 8。"=>lang.s("原始資料為 UTC+0；台灣時間填 8。","Source is UTC+0; enter 8 for Taiwan time.","Quelle: UTC+0. Für Taiwan 8 eingeben."),
    "同時輸出互動厚度圖（HTML）"=>lang.s("同時輸出互動厚度圖（HTML）","Also export interactive thickness chart (HTML)","Interaktives Dickendiagramm zusätzlich exportieren (HTML)"),
    "開始匯出"=>lang.s("開始匯出","Export","Export starten"),
    "開啟上次厚度圖"=>lang.s("開啟上次厚度圖","Open last chart","Letztes Diagramm"),
    "已預選最新備份："=>lang.s("已預選最新備份：","Latest backup preselected: ","Neueste Sicherung vorausgewählt: "),
    "預設資料夾無法讀取或沒有 ZIP／FDB，請手動選擇備份。"=>lang.s("預設資料夾無法讀取或沒有 ZIP／FDB，請手動選擇備份。","The default folder could not be read or has no ZIP/FDB. Choose a backup manually.","Der Standardordner ist nicht lesbar oder enthält kein ZIP/FDB. Wählen Sie eine Sicherung manuell."),
    "（原始 FDB）"=>lang.s("（原始 FDB）"," (raw FDB)"," (rohe FDB)"),
    "（ZIP，內含一份 FDB）"=>lang.s("（ZIP，內含一份 FDB）"," (ZIP containing one FDB)"," (ZIP mit einer FDB)"),
    "無法更新預設資料夾設定，但可繼續匯出。"=>lang.s("無法更新預設資料夾設定，但可繼續匯出。","Could not update the default-folder setting, but export can continue.","Die Standardordner-Einstellung konnte nicht aktualisiert werden; der Export kann fortgesetzt werden."),
    "尚未開始。程式只讀取本機備份，不會連線至任何系統。"=>lang.s("尚未開始。程式只讀取本機備份，不會連線至任何系統。","Ready. Reads a local backup only; no system connection.","Bereit. Liest nur eine lokale Sicherung; keine Systemverbindung."),
    "選擇 CSV 儲存位置"=>lang.s("選擇 CSV 儲存位置","Choose where to save the CSV","Speicherort für CSV auswählen"),
    "選擇 POS2000 備份檔"=>lang.s("選擇 POS2000 備份檔","Choose a POS2000 backup","POS2000-Sicherung auswählen"),
    "正在讀取備份並匯出，請稍候。"=>lang.s("正在讀取備份並匯出，請稍候。","Reading backup and exporting…","Sicherung wird gelesen und exportiert…"),
    "請檢查設定"=>lang.s("請檢查設定","Check settings","Einstellungen prüfen"),
    "無法匯出"=>lang.s("無法匯出","Export could not start","Export konnte nicht gestartet werden"),
    "無法開始進度更新。"=>lang.s("無法開始進度更新。","Could not start the progress timer.","Fortschrittsanzeige konnte nicht gestartet werden."),
    "未能開始匯出。"=>lang.s("未能開始匯出。","Export did not start.","Export wurde nicht gestartet."),
    "匯出未完成"=>lang.s("匯出未完成","Export not completed","Export nicht abgeschlossen"),
    "匯出失敗"=>lang.s("匯出失敗","Export failed","Export fehlgeschlagen"),
    "完成"=>lang.s("完成","Complete","Fertig"),
    "所選區間"=>lang.s("所選區間","Selected interval","Gewählter Zeitraum"),
    "筆掃描"=>lang.s("筆掃描","scans","Scans"),
    "時間區間內沒有掃描，CSV 只有欄名。"=>lang.s("時間區間內沒有掃描，CSV 只有欄名。","No scans in this interval. The CSV has headers only.","Keine Scans im Zeitraum. Die CSV enthält nur Spaltenüberschriften."),
    "同名輸出已存在，請選新檔名。"=>lang.s("同名輸出已存在，請選新檔名。","An output file already exists. Choose another name.","Eine Ausgabedatei existiert bereits. Wählen Sie einen anderen Namen."),
    "選擇備份"=>lang.s("選擇備份","Choose backup","Sicherung auswählen"),
    "另存 CSV"=>lang.s("另存 CSV","Save CSV as","CSV speichern"),
    "無法開啟厚度圖"=>lang.s("無法開啟厚度圖","Could not open the chart","Diagramm konnte nicht geöffnet werden"),
    "請用 Edge 或 Chrome 開啟輸出的 HTML 檔。"=>lang.s("請用 Edge 或 Chrome 開啟輸出的 HTML 檔。","Open the exported HTML in Edge or Chrome.","Öffnen Sie die exportierte HTML-Datei in Edge oder Chrome."),
    "請稍候"=>lang.s("請稍候","Please wait","Bitte warten"),
    "正在匯出，請等本次處理完成後再關閉。"=>lang.s("正在匯出，請等本次處理完成後再關閉。","Export is running. Please close the window after it finishes.","Der Export läuft. Schließen Sie das Fenster erst danach."),
    "請先選擇 FDB 或 ZIP 備份。"=>lang.s("請先選擇 FDB 或 ZIP 備份。","Choose an FDB or ZIP backup first.","Wählen Sie zuerst eine FDB- oder ZIP-Sicherung."),
    "請選擇 CSV 儲存位置。"=>lang.s("請選擇 CSV 儲存位置。","Choose where to save the CSV.","Wählen Sie den CSV-Speicherort."),
    "時間偏移請輸入 -14 到 +14 的整數小時。"=>lang.s("時間偏移請輸入 -14 到 +14 的整數小時。","Use a whole-hour time shift from -14 to +14.","Geben Sie einen ganzzahligen Zeitversatz von -14 bis +14 Stunden ein."),
    "時間格式請用 HH:MM:SS，例如 08:30:00。"=>lang.s("時間格式請用 HH:MM:SS，例如 08:30:00。","Use HH:MM:SS, for example 08:30:00.","Verwenden Sie HH:MM:SS, z. B. 08:30:00."),
    "起始時間必須早於結束時間。"=>lang.s("起始時間必須早於結束時間。","Start time must be before end time.","Der Beginn muss vor dem Ende liegen."),
    "日曆日期無效。"=>lang.s("日曆日期無效。","Invalid calendar date.","Ungültiges Kalenderdatum."),
    "匯出程序中斷，請確認輸出檔案。"=>lang.s("匯出程序中斷，請確認輸出檔案。","Export was interrupted. Check the output files.","Export wurde unterbrochen. Prüfen Sie die Ausgabedateien."),
    "無法開啟檔案選擇視窗"=>lang.s("無法開啟檔案選擇視窗","Could not open the file dialog","Dateidialog konnte nicht geöffnet werden"),
    "無法開啟"=>lang.s("無法開啟","Unable to open","Öffnen fehlgeschlagen"),
    "Windows 日期控制項無法初始化。"=>lang.s("Windows 日期控制項無法初始化。","Windows calendar controls could not be initialized.","Die Windows-Kalendersteuerung konnte nicht initialisiert werden."),
    "視窗註冊失敗。"=>lang.s("視窗註冊失敗。","Window registration failed.","Fensterregistrierung fehlgeschlagen."),
    "視窗或檔案控制項無法建立。"=>lang.s("視窗或檔案控制項無法建立。","The window or file controls could not be created.","Das Fenster oder seine Steuerelemente konnten nicht erstellt werden."),
    _=>key,
}}
fn lang_now()->Lang{APP.with(|a|a.borrow().lang)}
fn startup_status(lang:Lang,app:&App)->String{
    if let Some(path)=&app.preselected_latest{
        let name=path.file_name().map(|n|n.to_string_lossy().into_owned())
            .unwrap_or_else(||path.display().to_string());
        let kind=if path.extension().and_then(|x|x.to_str()).unwrap_or("").eq_ignore_ascii_case("fdb"){
            tr(lang,"（原始 FDB）")
        }else{tr(lang,"（ZIP，內含一份 FDB）")};
        format!("{}{name}{kind}",tr(lang,"已預選最新備份："))
    }else if app.default_folder_unavailable{
        tr(lang,"預設資料夾無法讀取或沒有 ZIP／FDB，請手動選擇備份。").to_owned()
    }else{
        tr(lang,"尚未開始。程式只讀取本機備份，不會連線至任何系統。").to_owned()
    }
}
unsafe fn initialize_default_folder(){
    let folder=read_default_folder();
    let mut preselected=None;
    let mut unavailable=false;
    if let Some(folder)=&folder{
        match latest_backup_in_folder(folder){
            Ok(path)=>preselected=Some(path),
            Err(_)=>unavailable=true,
        }
    }
    APP.with(|a|{
        let mut d=a.borrow_mut();
        d.default_folder=folder;
        d.preselected_latest=preselected;
        d.default_folder_unavailable=unavailable;
        if let Some(path)=&d.preselected_latest{text(d.w.src,path.as_os_str());}
        let status=startup_status(d.lang,&d);
        text(d.w.status,OsStr::new(&status));
    });
}
fn ws(s:&str)->Vec<u16>{s.encode_utf16().chain([0]).collect()}
fn native(s:&OsStr)->Vec<u16>{s.encode_wide().chain([0]).collect()}
unsafe fn say(owner:HWND,title:&str,text:&str,flags:u32){
    let t=ws(title);let s=ws(text);MessageBoxW(owner,s.as_ptr(),t.as_ptr(),MB_OK|flags);
}
unsafe fn text(hwnd:HWND,s:&OsStr){SetWindowTextW(hwnd,native(s).as_ptr());}
unsafe fn value(hwnd:HWND)->OsString{
    let n=GetWindowTextLengthW(hwnd).max(0).min(32_767) as usize;
    let mut buf=vec![0_u16;n+1];
    let used=GetWindowTextW(hwnd,buf.as_mut_ptr(),buf.len() as i32).max(0) as usize;
    OsString::from_wide(&buf[..used])
}
unsafe fn control(hwnd:HWND,i:HINSTANCE,class:&str,label:&str,style:u32,ex:u32,id:usize,r:(i32,i32,i32,i32))->io::Result<HWND>{
    let c=ws(class);let t=ws(label);
    let h=CreateWindowExW(ex,c.as_ptr(),t.as_ptr(),WS_CHILD|WS_VISIBLE|style,r.0,r.1,r.2,r.3,hwnd,id as HMENU,i,null());
    if h.is_null(){return Err(io::Error::last_os_error());}
    SendMessageW(h,WM_SETFONT,GetStockObject(DEFAULT_GUI_FONT) as usize,1);
    Ok(h)
}
unsafe fn make(hwnd:HWND)->io::Result<Widgets>{
    let i=GetModuleHandleW(null());
    let labels=RefCell::new(Vec::new());
    let label=|s:&'static str,r| {let h=control(hwnd,i,"STATIC",s,0,0,0,r)?;labels.borrow_mut().push((h,s));Ok::<_,io::Error>(h)};
    let edit=|s:&str,r,readonly|control(hwnd,i,"EDIT",s,WS_TABSTOP|ES_AUTOHSCROLL as u32|if readonly{ES_READONLY as u32}else{0},
        WS_EX_CLIENTEDGE,0,r);
    let button=|s:&'static str,id,r| {let h=control(hwnd,i,"BUTTON",s,WS_TABSTOP|BS_PUSHBUTTON as u32,0,id,r)?;labels.borrow_mut().push((h,s));Ok::<_,io::Error>(h)};
    let calendar=|r|control(hwnd,i,"SysDateTimePick32","",WS_TABSTOP|DTS_SHOWNONE,0,0,r);
    label("POS2000 備份匯出   ｜   歷史膜厚輪廓",(22,18,470,24))?;
    label("語言",(503,21,67,24))?;
    let language=control(hwnd,i,"COMBOBOX","",WS_TABSTOP|WS_VSCROLL|CBS_DROPDOWNLIST as u32,0,LANGUAGE,(565,16,145,140))?;
    for x in ["繁體中文","English","Deutsch"]{SendMessageW(language,CB_ADDSTRING,0,ws(x).as_ptr() as LPARAM);}
    SendMessageW(language,CB_SETCURSEL,0,0);
    label("① 選擇資料備份（.zip / .fdb）",(22,60,600,18))?;
    let src=edit("",(22,82,549,26),true)?;
    let pick_in=button("選擇備份…",PICK_IN,(584,81,125,28))?;
    label("② 選擇 CSV 儲存位置",(22,125,600,18))?;
    let dst=edit("",(22,147,549,26),true)?;
    let pick_out=button("另存 CSV…",PICK_OUT,(584,146,125,28))?;
    label("③ 查詢區間（選填，使用下方 UTC+X）",(22,192,650,18))?;
    label("起始（含）",(22,220,80,20))?;
    let from_day=calendar((105,215,143,29))?;
    let from_time=edit("00:00:00",(255,216,82,26),false)?;
    label("結束（不含）",(358,220,89,20))?;
    let until_day=calendar((448,215,143,29))?;
    let until_time=edit("00:00:00",(598,216,82,26),false)?;
    for h in [from_day,until_day]{
        let fmt=ws("yyyy-MM-dd");
        SendMessageW(h,DTM_SETFORMATW,0,fmt.as_ptr() as LPARAM);
        SendMessageW(h,DTM_SETSYSTEMTIME,GDT_NONE as usize,0);
    }
    for h in [from_time,until_time]{SendMessageW(h,LIMIT_TEXT,8,0);}
    label("日期未勾選就不限制該端。如要匯出整天，結束選隔日 00:00:00。",(22,252,690,20))?;
    label("查詢 UTC+X（小時）",(22,286,130,23))?;
    let offset=edit("8",(152,280,50,28),false)?;
    SendMessageW(offset,LIMIT_TEXT,3,0);
    label("原始資料為 UTC+0；台灣時間填 8。",(216,286,492,22))?;
    let chart=control(hwnd,i,"BUTTON","同時輸出互動厚度圖（HTML）",WS_TABSTOP|BS_AUTOCHECKBOX as u32,0,0,(22,317,600,23))?;
    SendMessageW(chart,SET_CHECK,CHECKED,0);
    labels.borrow_mut().push((chart,"同時輸出互動厚度圖（HTML）"));
    let run=button("開始匯出",RUN,(22,357,134,34))?;
    let open=button("開啟上次厚度圖",OPEN_RESULT,(168,357,171,34))?;
    EnableWindow(open,0);
    let status=label("尚未開始。程式只讀取本機備份，不會連線至任何系統。",(22,405,695,62))?;
    Ok(Widgets{src,dst,from_day,from_time,until_day,until_time,offset,chart,run,open,status,pick_in,pick_out,language,labels:labels.into_inner()})
}
unsafe fn change_language(hwnd:HWND){
    APP.with(|data|{
        let mut d=data.borrow_mut();
        if d.receiver.is_some(){return;}
        let lang=match SendMessageW(d.w.language,CB_GETCURSEL,0,0){1=>Lang::En,2=>Lang::De,_=>Lang::Zh};
        let input=PathBuf::from(value(d.w.src));let old=PathBuf::from(value(d.w.dst));
        if !old.as_os_str().is_empty(){
            let new=lang.retitle_unsaved(d.lang,&input,&old);
            if new!=old{text(d.w.dst,new.as_os_str());}
        }
        d.lang=lang;
        for &(w,k) in &d.w.labels{text(w,OsStr::new(tr(lang,k)));}
        text(hwnd,OsStr::new(&caption(lang)));
        let status=startup_status(lang,&d);
        text(d.w.status,OsStr::new(&status));
    });
}
unsafe fn file_dialog(hwnd:HWND,save:bool,suggested:Option<&OsStr>,initial_dir:Option<&Path>)->io::Result<Option<PathBuf>>{
    let lang=lang_now();
    let filter=ws(if save{lang.s("CSV 統計檔 (*.csv)\0*.csv\0\0","CSV file (*.csv)\0*.csv\0\0","CSV-Datei (*.csv)\0*.csv\0\0")}else{
        lang.s("POS2000 備份 (*.zip;*.fdb)\0*.zip;*.fdb\0\0","POS2000 backups (*.zip;*.fdb)\0*.zip;*.fdb\0\0","POS2000-Sicherungen (*.zip;*.fdb)\0*.zip;*.fdb\0\0")
    });
    let title=ws(tr(lang,if save{"選擇 CSV 儲存位置"}else{"選擇 POS2000 備份檔"}));
    let ext=ws("csv");
    let mut name=vec![0u16;32_768];
    if let Some(s)=suggested{
        let items=native(s);if items.len()<name.len(){name[..items.len()].copy_from_slice(&items);}
    }
    let initial_dir_wide=initial_dir.map(|dir|native(dir.as_os_str()));
    let mut o=OPENFILENAMEW::default();
    o.lStructSize=size_of::<OPENFILENAMEW>() as u32;o.hwndOwner=hwnd;
    if let Some(dir)=&initial_dir_wide{o.lpstrInitialDir=dir.as_ptr();}
    o.lpstrFilter=filter.as_ptr();o.nFilterIndex=1;o.lpstrTitle=title.as_ptr();
    o.lpstrFile=name.as_mut_ptr();o.nMaxFile=name.len() as u32;
    o.Flags=OFN_EXPLORER|OFN_NOCHANGEDIR|OFN_PATHMUSTEXIST|if save{0}else{OFN_FILEMUSTEXIST};
    if save{o.lpstrDefExt=ext.as_ptr();}
    let ok=if save{GetSaveFileNameW(&mut o)}else{GetOpenFileNameW(&mut o)};
    if ok==0 {
        let err=CommDlgExtendedError();
        return if err==0 {Ok(None)} else {Err(invalid(format!("{} ({err})",tr(lang,"無法開啟檔案選擇視窗"))))}
    }
    let end=name.iter().position(|n|*n==0).unwrap_or(name.len());
    Ok(Some(PathBuf::from(OsString::from_wide(&name[..end]))))
}
unsafe fn bound(day:HWND,time:HWND)->io::Result<Option<String>>{
    let mut date=SYSTEMTIME::default();
    let rc=SendMessageW(day,DTM_GETSYSTEMTIME,0,(&mut date as *mut SYSTEMTIME) as LPARAM);
    if rc==GDT_NONE as isize{return Ok(None)}
    if rc!=GDT_VALID as isize{return Err(invalid("日曆日期無效。"));}
    let time=value(time).to_string_lossy().trim().to_owned();
    Ok(Some(format!("{:04}-{:02}-{:02}T{}",date.wYear,date.wMonth,date.wDay,if time.is_empty(){"00:00:00"}else{&time})))
}
unsafe fn set_busy(app:&mut App,on:bool){
    for h in [app.w.pick_in,app.w.pick_out,app.w.from_day,app.w.from_time,app.w.until_day,app.w.until_time,app.w.offset,app.w.chart,app.w.run,app.w.language]{
        EnableWindow(h,if on{0}else{1});
    }
    EnableWindow(app.w.open,if !on && app.last_chart.is_some(){1}else{0});
}
unsafe fn begin(hwnd:HWND){
    let lang=lang_now();
    let req=APP.with(|data|{
        let d=data.borrow();let w=&d.w;
        UiRequest::new(value(w.src).into(),value(w.dst).into(),bound(w.from_day,w.from_time)?,bound(w.until_day,w.until_time)?,
            &value(w.offset).to_string_lossy(),SendMessageW(w.chart,GET_CHECK,0,0)==CHECKED as isize).map(|r|r.with_language(lang))
    });
    let req=match req{Ok(r)=>r,Err(e)=>{say(hwnd,tr(lang,"請檢查設定"),tr(lang,&e.to_string()),MB_ICONWARNING);return;}};
    // Install the progress timer before starting work so the UI cannot get stuck on spawn failure.
    if SetTimer(hwnd,TIMER,150,None)==0{say(hwnd,tr(lang,"無法匯出"),tr(lang,"無法開始進度更新。"),MB_ICONERROR);return;}
    let (tx,rx)=mpsc::channel::<Outcome>();
    APP.with(|data|{
        let mut app=data.borrow_mut();app.receiver=Some(rx);app.last_chart=None;
        set_busy(&mut app,true);text(app.w.status,OsStr::new(tr(lang,"正在讀取備份並匯出，請稍候。")));
    });
    let spawned=thread::Builder::new().name("pos-fdb-export".to_owned()).spawn(move||{
        let result=req.execute()
            .map(|n|(n,req.output,req.chart,req.offset)).map_err(|e|e.to_string());
        let _=tx.send(result);
    });
    if let Err(e)=spawned{
        KillTimer(hwnd,TIMER);
        APP.with(|data|{let mut app=data.borrow_mut();app.receiver=None;set_busy(&mut app,false);text(app.w.status,OsStr::new(tr(lang,"未能開始匯出。")));});
        say(hwnd,tr(lang,"無法匯出"),&e.to_string(),MB_ICONERROR);
    }
}
unsafe fn poll(hwnd:HWND){
    let lang=lang_now();
    let next=APP.with(|d|{
        let app=d.borrow();app.receiver.as_ref().map(|r|r.try_recv())
    });
    let r=match next{Some(Ok(x))=>x,Some(Err(TryRecvError::Disconnected))=>Err(tr(lang,"匯出程序中斷，請確認輸出檔案。").to_owned()),_=>return};
    KillTimer(hwnd,TIMER);
    let failed=r.as_ref().err().cloned();
    APP.with(|data|{
        let mut app=data.borrow_mut();app.receiver=None;
        let status=match r {
            Ok((count,out,chart,offset))=>{
                app.last_chart=chart;
                format!("{}: {} ({}): {count} {}.\r\n{}",tr(lang,"完成"),tr(lang,"所選區間"),crate::utc_label(offset),tr(lang,"筆掃描"),out.display())
            }
            Err(ref msg)=>format!("{}: {msg}",tr(lang,"匯出未完成")),
        };
        set_busy(&mut app,false);
        text(app.w.status,OsStr::new(&status));
    });
    if let Some(error)=failed {
        let msg=if error.contains("overwrite") {format!("{}\r\n{error}",tr(lang,"同名輸出已存在，請選新檔名。"))}else{error};
        say(hwnd,tr(lang,"匯出失敗"),&msg,MB_ICONERROR);
    }
}
unsafe extern "system" fn wndproc(hwnd:HWND,msg:u32,w:WPARAM,l:LPARAM)->LRESULT{
    match msg {
        WM_CREATE=>{
            match make(hwnd){
                Ok(w)=>{APP.with(|a|a.borrow_mut().w=w);initialize_default_folder();}
                Err(_)=>return -1
            }
            0
        }
        WM_COMMAND if (w&0xffff)==LANGUAGE && ((w>>16)&0xffff)==CBN_SELCHANGE as usize=>{change_language(hwnd);0}
        WM_COMMAND if (w>>16)&0xffff==0=>{
            let id=w&0xffff;
            if !matches!(id,PICK_IN|PICK_OUT|RUN|OPEN_RESULT){return DefWindowProcW(hwnd,msg,w,l);}
            if APP.with(|a|a.borrow().receiver.is_some()){return 0;}
            let lang=lang_now();
            match id{
                PICK_IN=>{
                    let initial=APP.with(|a|{
                        let d=a.borrow();
                        let current=PathBuf::from(value(d.w.src));
                        current.parent().filter(|parent|!parent.as_os_str().is_empty())
                            .map(|parent|parent.to_path_buf()).or_else(||d.default_folder.clone())
                    });
                    match file_dialog(hwnd,false,None,initial.as_deref()){
                        Ok(Some(p))=>{
                            let parent=p.parent().filter(|parent|!parent.as_os_str().is_empty())
                                .map(|parent|parent.to_path_buf());
                            let saved=parent.as_ref().map(|folder|save_default_folder(folder));
                            APP.with(|a|{
                                let mut d=a.borrow_mut();
                                text(d.w.src,p.as_os_str());
                                if let Some(folder)=parent{d.default_folder=Some(folder);}
                                d.preselected_latest=None;
                                d.default_folder_unavailable=false;
                                let status=match saved{
                                    Some(Err(_))=>tr(lang,"無法更新預設資料夾設定，但可繼續匯出。").to_owned(),
                                    _=>startup_status(lang,&d),
                                };
                                text(d.w.status,OsStr::new(&status));
                            });
                        }
                        Ok(None)=>(),
                        Err(e)=>say(hwnd,tr(lang,"選擇備份"),&e.to_string(),MB_ICONERROR),
                    }
                }
                PICK_OUT=>{
                    let (src,initial)=APP.with(|a|{
                        let d=a.borrow();
                        let src=PathBuf::from(value(d.w.src));
                        let dst=PathBuf::from(value(d.w.dst));
                        let initial=dst.parent().filter(|parent|!parent.as_os_str().is_empty())
                            .map(|parent|parent.to_path_buf()).or_else(||d.default_folder.clone());
                        (src,initial)
                    });
                    let default=lang.default_name(&src,false);
                    match file_dialog(hwnd,true,Some(&default),initial.as_deref()){
                        Ok(Some(p))=>APP.with(|a|{let d=a.borrow();text(d.w.dst,p.as_os_str());}),
                        Ok(None)=>(),
                        Err(e)=>say(hwnd,tr(lang,"另存 CSV"),&e.to_string(),MB_ICONERROR),
                    }
                }
                RUN=>begin(hwnd),
                OPEN_RESULT=>{
                    let p=APP.with(|a|a.borrow().last_chart.clone());
                    if let Some(p)=p{
                        let file=native(p.as_os_str());let open=ws("open");
                        let rc=ShellExecuteW(hwnd,open.as_ptr(),file.as_ptr(),null(),null(),SW_SHOWNORMAL);
                        if (rc as isize)<=32{say(hwnd,tr(lang,"無法開啟厚度圖"),tr(lang,"請用 Edge 或 Chrome 開啟輸出的 HTML 檔。"),MB_ICONWARNING);}
                    }
                }
                _=>(),
            }
            0
        }
        WM_TIMER if w==TIMER=>{poll(hwnd);0}
        WM_CLOSE=>{
            if APP.with(|d|d.borrow().receiver.is_some()){
                let lang=lang_now();say(hwnd,tr(lang,"請稍候"),tr(lang,"正在匯出，請等本次處理完成後再關閉。"),MB_ICONINFORMATION);
            }else{DestroyWindow(hwnd);}
            0
        }
        WM_DESTROY=>{PostQuitMessage(0);0}
        _=>DefWindowProcW(hwnd,msg,w,l),
    }
}
pub(super) fn show(){
    unsafe{
        let ic=INITCOMMONCONTROLSEX{dwSize:size_of::<INITCOMMONCONTROLSEX>() as u32,dwICC:ICC_DATE_CLASSES};
        if InitCommonControlsEx(&ic)==0{
            say(null_mut(),"無法開啟","Windows 日期控制項無法初始化。",MB_ICONERROR);return;
        }
        let instance=GetModuleHandleW(null());
        let name=ws("Pos2000FdbStatsGui");
        let caption=ws(&caption(Lang::Zh));
        let cls=WNDCLASSW{style:0,lpfnWndProc:Some(wndproc),hInstance:instance,hCursor:LoadCursorW(null_mut(),IDC_ARROW),
            hbrBackground:(5+1) as HBRUSH,lpszClassName:name.as_ptr(),..Default::default()};
        if RegisterClassW(&cls)==0{say(null_mut(),"無法開啟","視窗註冊失敗。",MB_ICONERROR);return;}
        let hwnd=CreateWindowExW(WS_EX_CONTROLPARENT,name.as_ptr(),caption.as_ptr(),WS_OVERLAPPED|WS_CAPTION|WS_SYSMENU|WS_MINIMIZEBOX,
            CW_USEDEFAULT,CW_USEDEFAULT,746,520,null_mut(),null_mut(),instance,null());
        if hwnd.is_null(){say(null_mut(),"無法開啟","視窗或檔案控制項無法建立。",MB_ICONERROR);return;}
        ShowWindow(hwnd,SW_SHOWNORMAL);
        let mut msg=MSG::default();
        while GetMessageW(&mut msg,null_mut(),0,0)>0{
            if IsDialogMessageW(hwnd,&msg)==0 {TranslateMessage(&msg);DispatchMessageW(&msg);}
        }
    }
}
