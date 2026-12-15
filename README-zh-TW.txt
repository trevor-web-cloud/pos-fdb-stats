POS2000｜FDB 備份統計匯出器 0.24.2（Rust）
================================================
畫面與發行檔標示 0.24.2；Cargo 套件版本為 0.24.2，兩者是同一版。
輸入：完整、已停止變動的備份 .fdb、只含一份 .fdb 的 ZIP，或資料夾（本機或 SMB UNC，自動讀取其中最新一個 ZIP 或 FDB 備份）。
輸出：一條 ProcessID 3 輪廓一列的 UTF-8 BOM CSV。不要用運行中的資料庫檔。
套件內有固定依賴與 Cargo Vendor；離線編譯不需要網路。不需要 Firebird 服務、帳號或密碼。不修改輸入、不覆蓋既有輸出。

Windows 執行檔六版本（0.24.2）：同一份原始碼、功能完全相同，只有 CPU 架構、CRT 連結方式、目標系統與檔案大小不同。
- pos-fdb-stats-0.24.2-msvc.exe：x64 動態 CRT 版。檔案較小，但電腦須已安裝 Microsoft Visual C++ 執行環境（VCRUNTIME140.dll），缺少時程式開不起來。
- pos-fdb-stats-0.24.2-msvc-crt-static.exe：x64 CRT 靜態版。檔案較大，但執行環境已包進 exe，真單一檔案、不依賴 VCRUNTIME140.dll；多數 64 位元 Windows 電腦建議選這個，複製到其他電腦也能直接跑。
- pos-fdb-stats-0.24.2-msvc-x86.exe：x86（32 位元）動態 CRT 版，給 32 位元 Windows，須有 Visual C++ 執行環境。
- pos-fdb-stats-0.24.2-msvc-crt-static-x86.exe：x86 CRT 靜態版，給 32 位元 Windows 10/11，不依賴執行環境。x86 版在 64 位元 Windows 也能跑，但優先用 x64 版。
- pos-fdb-stats-0.24.2-msvc-crt-static-win7-x86.exe：Windows 7 專用 x86 CRT 靜態版，32 位元 Win7 選這個。
- pos-fdb-stats-0.24.2-msvc-crt-static-win7.exe：Windows 7 專用 x64 CRT 靜態版，64 位元 Win7 選這個。
六種版本可在同一台電腦並存，選一種用即可，都不用安裝。
相容性：Windows 10/11 已驗證（四個一般版）；一般版在 Win7 無法啟動（Rust 標準函式庫靜態匯入 Win8/10 API），Win7 請用 win7 專用版（匯入表已驗證無 Win8/10 專屬函式，待實機確認）；Windows XP 不支援。

0.24.2 變更（CSV 欄位與數值計算不變）：圖表 HTML 改為 Internet Explorer 11 相容（JavaScript ES5、CSS IE11 安全版面），Win7 機器預設瀏覽器可正常顯示厚度圖；功能與三語系不變。0.24.1 新增 Windows 7 專用 CRT 靜態 x86／x64 兩版。
0.24 變更（CSV 欄位與數值計算不變）：新增 x86（32 位元）動態與 CRT 靜態兩版，與 x64 兩版同源同功能，共四版；
0.23 的預設資料夾最新 .zip／.fdb 預選、原始 FDB 與壓縮一次 ZIP 直接讀取、巢狀 ZIP 明確錯誤，四版行為相同。

備用 Windows 11（已安裝 Rust/Cargo 和 MSVC Build Tools）：
1. 用 SHA-256 核對下載包，解壓到新的目錄。
2. 將備份 ZIP 或 .fdb 放到本機資料夾，例如 D:\Backup\Input。ZIP 可直接用，不用先解開。
3. 用 MSVC x64 Developer PowerShell 在解壓目錄執行 Windows-Commands.txt 內指令。
4. 用空白 FDB 先驗收：應只有 CSV 標頭。已提供的同版完整 FDB 預期 3006 列。
5. 關閉程式即可，沒有安裝或服務要回滾。只需保留原備份，並分開管理新產出的 CSV。

CSV 保留：原始掃描時間、ProcessID、ProcessDataID、RefValue、2Sigma、Min、Max、Scaling、Count、XAverage、原始 ProfileData_Raw 差分字串，以及解碼後 P1–P360。七個計算欄不覆寫原廠值。
本專案將原始時間視為 UTC+0，CSV 保留 DateRaw_UTC+0，另輸出換算欄如 DateTime_UTC+8、DateTime_UTC-5 或 DateTime_UTC+0，及 UTCOffsetHours_Applied。預設 +8；可設定 -14 到 +14 整數小時（--utc-offset-hours）。若 Excel/Power Query 引用舊時間欄名，需改用新名稱。HTML 區間、已選掃描及提示均標示同一 UTC+X。
Min/Max 為360個點的極值；Range=Max−Min；ProfileMean 是輪廓中心，不是獨立測量的平均膜厚。
Sigma_Pop 使用 N 分母；TwoSigma_Abs=2×Sigma_Pop；百分比=100×TwoSigma_Abs/輪廓中心（中心 <=0 留白）。
保留來源數值和 Firebird 的原始時間，不換算厚度單位。

格式限界：只驗證提供的 Firebird ODS 11.1、8192-byte page、POS2000 表配置、
ProcessID 3、360 點 A,100 輪廓，僅處理符合條件的單段主記錄；不重建 SQL 交易可見性，
不支援通用 Firebird、分段記錄、其他版型或進行中的備份。
匯出是檔案中的候選輪廓，不是全庫成功還原。只與既有 CPD 比對過其中 1116 條；其餘未有 CPD 逐筆確認。
日後更換 POS2000 版本或 FDB 版型，先用單獨樣本重新驗證。

時間區間與厚度圖（同一支程式）：
--from：含起點；--until：不含終點；兩者都以選定的 UTC+X 解讀，不取用 Windows 時區。
YYYY-MM-DD 代表該日 00:00:00；亦可輸入 YYYY-MM-DDTHH:MM:SS.ffff，勿附時區尾碼。
例如輸出 11/26 和 11/27，選 --from 2026-11-26 --until 2026-11-28。
不指定時間即匯出全部。可只設單邊。--chart <新檔名.html> 選配，和 CSV 使用同一批資料。
用 Edge 開啟 HTML，無需連線。熱圖一列一筆，行距不代表等時間；點熱圖或下方選單切換單次完整輪廓。
相對中心模式看每筆的相對偏差，不表示規格、不自動平均不同產品。本版圖表最多5,000筆；超過請縮小區間。

ZIP 限制：只讀一份非加密、正常 .fdb，支援 Stored / Deflate，不接受 CPD、巢狀 ZIP（壓縮兩次）、多份 FDB 或損壞檔；巢狀 ZIP 會明確提示先解開一層，或改選原始 .fdb／只含一份 .fdb 的 ZIP。
ZIP 與解開的 FDB 各上限 2 GiB。程式在本機暫存目錄串流建立 FDB 副本，驗證 ZIP 的 CRC，讀完會清理。
暫存磁碟請留出至少 ZIP 內 FDB 解開後的大小；例如這份完整備份需要約 424 MB（另加 CSV/HTML 輸出空間）。
若原本資料就是 .fdb，仍可直接傳 .fdb，不建立解壓副本。

視窗版操作：雙擊 Windows x64 GUI .exe；不必打 PowerShell。
預設資料夾與最新備份（0.21，0.22 擴充）：在 exe 旁放 pos-fdb-stats.config.txt，內容例如
DefaultFolder=\\NAS\Share\POS2000（本機資料夾亦可，UNC 路徑原樣保存）。開啟程式時會掃描該資料夾，
預選最新一個備份，.zip（壓縮一次、內含一份 .fdb）與原始 .fdb 都納入比較、取整體最新者
（-YYYYMMDD-HHMMSS 兩種副檔名都依檔名時間排序，其他名稱依修改時間，.tmp-* 暫存檔忽略），
狀態列會顯示檔名與類型（原始 FDB 或 ZIP）；選擇備份的視窗也直接開在該資料夾。手動選過備份後，DefaultFolder 會更新為該檔所在資料夾，
下次開啟自動記住。資料夾不存在、無法讀取、離線或沒有 ZIP／FDB 時，輸入欄留空並在狀態列提示手動選擇，不會當掉。
注意：預設資料夾是離線的 SMB 分享時，開啟視窗可能被 Windows 網路逾時延遲。備份只讀取不寫入；
CSV 與圖表輸出仍須是本機路徑。不保存 SMB 密碼，Windows 須已登入該分享。
由「語言」選繁體中文／English／Deutsch。
原廠 Windows 開檔／另存視窗的系統按鈕會跟隨 Windows 本身的顯示語言。
程式介面、新輸出 HTML 的預設語言、預設 CSV 和圖表檔名跟著程式選擇。新 HTML 也可自行切換語言。
自訂檔名與已輸出檔案不會被重新命名；切換語言不會改變原始資料、CSV 欄名或數字。
例：原始備份 Backup.zip，繁中 Backup_厚度統計.csv / Backup_厚度分布.html，
英文 Backup_Thickness_Statistics.csv / Backup_Thickness_Profile.html，
德文 Backup_Dickenstatistik.csv / Backup_Dickenprofil.html。
本套件為原始碼，不含正式資料庫或客戶生產資料。Windows 編譯完成；2026-12-11 已在 Windows 11 實機驗收通過（空白 FDB、已知備份列數比對、原生視窗逐項走查）。


0.19 風險改善（相對 0.18，CSV 欄位與數值計算不變）：
- 跳過原因分項：stdout 第一行 ID3_exported=... 維持原格式，stderr 另印 omitted_detail=non_primary/header_out_of_range/header_process_other/profile_format，及 layout 指紋 ODS-11.1/8192/HREL-133/PREL-134/A,100/360。
- 0.18 有一個漏計：ProcessID 非 3/5 的表頭會被靜默跳過、不計入 omitted；0.19 計入 header_process_other。
- 重複鍵不再只報一句話：錯誤含 ProcessDataID／profile parent、所在 data page 與 record 編號。
- 指標頁／資料頁／記錄偏移的 unwrap() 改為帶頁號的 InvalidData 錯誤，不再 panic。
- 測試不再依賴真實備份：新增合成 FDB 夾具（最小有效 ODS 11.1，1 筆掃描），read_db／export 路徑在無生產資料下也會實際跑到；真實備份測試仍為 env-gated。
- 未改：版型仍鎖死上述 layout、仍不重建交易可見性、仍只匯出 ProcessID 3、單位仍未確認。換 POS2000 版本仍須先以單獨樣本重新驗證。

0.20 變更（CSV 欄位與數值計算不變）：
- Windows 執行檔改由 GitHub Actions 以 MSVC 工具鏈編譯（windows-latest，目標 x86_64-pc-windows-msvc），取代 MinGW 交叉編譯。
- 相對 0.19 無程式碼／邏輯變更；CSV 欄位與數值計算不變。

0.21 變更（CSV 欄位與數值計算不變）：
- 預設資料夾：exe 旁 pos-fdb-stats.config.txt 的 DefaultFolder=<路徑>（本機或 SMB UNC，原樣保存）。
  GUI 開啟時預選該資料夾最新 ZIP、選檔視窗開在該資料夾、手動選檔後記住其資料夾。
- 命令列：輸入資料夾（本機或 SMB UNC）會自動讀取其中最新 ZIP 並印出 Latest ZIP selected: ...。
  最新定義為檔名 -YYYYMMDD-HHMMSS 時間最新者，其他 ZIP 依修改時間；.tmp-* 暫存檔忽略。
- 備份輸入可自 SMB UNC 路徑唯讀讀取（ZIP 仍解到本機暫存）；CSV／圖表輸出維持本機路徑且不覆蓋。
- 解析器、CSV 欄位與數值計算不變。

0.22 變更（CSV 欄位與數值計算不變）：
- 最新備份選取同時考慮原始 .fdb 與壓縮一次的 .zip（內含一份 .fdb）：GUI 開啟預選與命令列資料夾輸入
  都取整體最新者，-YYYYMMDD-HHMMSS 兩種副檔名都依檔名時間排序，其他名稱依修改時間；
  .tmp-* 暫存檔、其他副檔名與資料夾忽略。命令列印出 Latest backup selected: ... 並標示類型，
  GUI 狀態列顯示預選檔名與類型。
- 原始 .fdb 與壓縮一次的 ZIP 都可直接讀取：GUI 預選、GUI 手動選檔、命令列檔案輸入、命令列資料夾輸入皆可。
- 巢狀 ZIP（壓縮兩次）不遞迴讀取，改為明確錯誤提示：先解開一層，或改選原始 .fdb／只含一份 .fdb 的 ZIP。
- DefaultFolder 設定格式不變，0.21 設定檔可繼續使用。解析器、CSV 欄位與數值計算不變。

去識別化（GitHub 版，2026-12-11）：內部資料庫檔名改為通用範例 Backup、範例路徑改為 D:\Backup、GUI 文案移除特定系統名稱；表名等為解析必需的位元組簽名，無法去除。CSV 欄位與數值計算不變。
