use std::io;
#[cfg(any(windows,test))]
use std::{ffi::OsString, path::{Path,PathBuf}};
#[derive(Clone,Copy,PartialEq,Eq,Debug,Default)]
pub enum Lang { #[default] Zh, En, De }
impl Lang {
 pub fn parse(s:&str)->io::Result<Self>{
    match s { "zh-TW"=>Ok(Self::Zh),"en"=>Ok(Self::En),"de"=>Ok(Self::De),_=>Err(io::Error::new(io::ErrorKind::InvalidInput,"language must be zh-TW, en or de")) }
 }
 pub fn code(self)->&'static str{match self{Self::Zh=>"zh-TW",Self::En=>"en",Self::De=>"de"}}
 #[cfg(any(windows,test))]
 pub fn s(self,z:&'static str,e:&'static str,d:&'static str)->&'static str{match self{Self::Zh=>z,Self::En=>e,Self::De=>d}}
 #[cfg(any(windows,test))]
 pub fn default_name(self,input:&Path,chart:bool)->OsString{
    let mut name=input.file_stem().map(|s|s.to_os_string()).unwrap_or_else(||"POS2000".into());
    name.push(if chart {self.s("_厚度分布.html","_Thickness_Profile.html","_Dickenprofil.html")}
              else {self.s("_厚度統計.csv","_Thickness_Statistics.csv","_Dickenstatistik.csv")});
    name
 }
 #[cfg(any(windows,test))]
 pub fn chart_path(self,input:&Path,output:&Path)->PathBuf{
    if output.file_name()==Some(self.default_name(input,false).as_os_str()){
        output.with_file_name(self.default_name(input,true))
    }else{output.with_extension("html")}
 }
 #[cfg(any(windows,test))]
 pub fn retitle_unsaved(self,old:Self,input:&Path,output:&Path)->PathBuf{
    if output.file_name()==Some(old.default_name(input,false).as_os_str()){
        output.with_file_name(self.default_name(input,false))
    }else{output.to_path_buf()}
 }
}
#[cfg(test)]
mod test {
 use super::*;
 #[test] fn localized_names_preserve_user_names(){
    let input=Path::new("Backup.zip");
    assert_eq!(Lang::En.default_name(input,false),"Backup_Thickness_Statistics.csv");
    assert_eq!(Lang::De.default_name(input,true),"Backup_Dickenprofil.html");
    assert_eq!(Lang::Zh.default_name(input,false),"Backup_厚度統計.csv");
    let out=Path::new("Reports").join(Lang::Zh.default_name(input,false));
    let moved=Lang::De.retitle_unsaved(Lang::Zh,input,&out);
    assert_eq!(moved.file_name().unwrap(),"Backup_Dickenstatistik.csv");
    assert_eq!(moved.parent(),out.parent());
    let custom=Path::new("Reports").join("Lot 5.csv");
    assert_eq!(Lang::En.retitle_unsaved(Lang::Zh,input,&custom),custom);
    assert_eq!(Lang::En.chart_path(input,&custom),custom.with_extension("html"));
    assert_eq!(Lang::De.chart_path(input,&moved).file_name().unwrap(),"Backup_Dickenprofil.html");
 }
}
