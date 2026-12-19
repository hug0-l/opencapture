/* OpenCapture localization runtime: dictionary lookup, template patterns, DOM translation
 * with live mutation tracking, and English / Traditional Chinese (zh-Hant) switching.
 * Works as a classic browser script (window.OcI18n) and as a CommonJS module for Node
 * dictionary/parity tests. English is the default; the chosen language persists in
 * localStorage under "opencapture.language" and is mirrored on <html lang="...">. */
(function (root, factory) {
  if (typeof module === 'object' && module.exports) {
    module.exports = factory(null);
  } else {
    root.OcI18n = factory(root);
  }
})(typeof globalThis !== 'undefined' ? globalThis : this, function (global) {
  'use strict';

  const STORAGE_KEY = 'opencapture.language';
  const SUPPORTED = ['en', 'zh-Hant'];
  const LANGUAGES = [
    { code: 'en', label: 'English' },
    { code: 'zh-Hant', label: '繁體中文' },
  ];
  const ZH_HANT = {
  "OpenCapture Console": "OpenCapture 控制台",
  "Skip to content": "跳至主要內容",
  "OpenCapture": "OpenCapture",
  "Capture control console": "擷取控制台",
  "Connecting…": "連線中…",
  "v—": "v—",
  "Language": "介面語言",
  "OpenAPI": "OpenAPI",
  "Live Capture": "即時擷取",
  "Tape Capture": "磁帶擷取",
  "Source Manager": "來源管理員",
  "Group Portal": "群組入口",
  "Live Stream": "即時串流",
  "System Settings": "系統設定",
  "Live Stores": "即時儲存區",
  "Triggers": "觸發器",
  "SNMP": "SNMP",
  "Three-pane capture workbench: pick a channel on the left, start it from": "三欄式擷取工作台：在左側選擇頻道，從",
  "Channel Previews": "頻道預覽",
  ", and follow its details and status on the right. Recording uses": "啟動，並在右側追蹤其詳細資料與狀態。錄製會使用",
  "0 channels": "0 個頻道",
  "Selection Panel": "選擇面板",
  "Channel Groups": "頻道群組",
  "Status": "狀態",
  "Channels": "頻道",
  "Channel Groups are derived from the live channel list by": "頻道群組由即時頻道清單透過",
  ": All Channels, one group per trigger kind and one per source name. Select a group to filter Channel Previews.": "推導而來：所有頻道、每種觸發器類型一組、每個來源名稱一組。選取群組以篩選頻道預覽。",
  "Per-channel status rows (Channel Status) are listed in the Status panel on the right.": "各頻道狀態列（頻道狀態）列於右側的狀態面板。",
  "Select a channel to inspect it in Channel Display and Information.": "選取頻道以在頻道顯示與資訊中檢視。",
  "Record All": "全部錄製",
  "Stop All": "全部停止",
  "Gang ▾": "聯動 ▾",
  "Gang All": "全部聯動",
  "Ungang All": "全部取消聯動",
  "Record Ganged": "錄製聯動頻道",
  "Stop Ganged": "停止聯動頻道",
  "Record Ganged Custom": "自訂錄製聯動頻道",
  "Preferences": "偏好設定",
  "Sort": "排序",
  "Name": "名稱",
  "Source": "來源",
  "Trigger": "觸發器",
  "Filter": "篩選",
  "All Channels ×": "所有頻道 ×",
  "0 shown": "顯示 0 個",
  "Loading channels…": "正在載入頻道…",
  "Channel Display and Information": "頻道顯示與資訊",
  "No channel selected.": "未選取頻道。",
  "0 rows": "0 列",
  "Channel Status": "頻道狀態",
  "Channel": "頻道",
  "State": "狀態",
  "Loading…": "載入中…",
  "Workflows & Jobs": "工作流程與作業",
  "workflow documents · channel setup · job history": "工作流程文件 · 頻道設定 · 作業歷程",
  "Action Editor": "動作編輯器",
  "new Capture action": "新擷取動作",
  "Tabbed Program/Trigger/Outputs editor for Capture actions and Sources/Labels/Outputs/Settings editor for Tape actions (23 Tape Action Settings + Time Code Burn-in Filter). Saves through": "擷取動作的分頁式節目／觸發器／輸出編輯器，以及磁帶動作的來源／標籤／輸出／設定編輯器（23 項磁帶動作設定 + 時間碼燒錄濾鏡）。透過以下端點儲存：",
  "Workflow": "工作流程",
  "New workflow": "新工作流程",
  "Workflow Name": "工作流程名稱",
  "Action": "動作",
  "Capture": "擷取",
  "Tape": "磁帶",
  "Load workflow": "載入工作流程",
  "New action": "新動作",
  "Program": "節目",
  "Primary Output": "主要輸出",
  "Secondary Output": "次要輸出",
  "Tertiary Output": "第三輸出",
  "Sources": "來源",
  "Labels": "標籤",
  "Outputs": "輸出",
  "Settings": "設定",
  "Channel Group": "頻道群組",
  "Cue Mode": "提示模式",
  "Disabled": "已停用",
  "Enabled": "已啟用",
  "Auto Re-Cue": "自動重新提示",
  "Time-Shift (seconds)": "時移（秒）",
  "Timecode Override Enable": "啟用時間碼覆寫",
  "Timecode Override": "時間碼覆寫",
  "Ignore Lost Frames": "忽略遺失影格",
  "Delete files on failure": "失敗時刪除檔案",
  "Enforce Required Labels to Record": "強制必要的錄製標籤",
  "Create 708 Caption Data": "建立 708 字幕資料",
  "Process Stagger Duration (seconds)": "處理交錯持續時間（秒）",
  "Restrict Input": "限制輸入",
  "Select Frame Type": "選取影格類型",
  "(any)": "（任意）",
  "2160p-4K": "2160p-4K",
  "2160p-UHD": "2160p-UHD",
  "1080i": "1080i",
  "1080p": "1080p",
  "720p": "720p",
  "625i-PAL": "625i-PAL",
  "525i-NTSC": "525i-NTSC",
  "Frame Rate": "影格率",
  "any": "任意",
  "Warning Only": "僅警告",
  "Enable Labels": "啟用標籤",
  "Manual": "手動",
  "DAI": "DAI",
  "RecurringSegment": "週期分段",
  "CalDav": "CalDAV",
  "WebService": "Web 服務",
  "Segment minutes": "分段分鐘數",
  "RecurringSegment only (5–480).": "僅 RecurringSegment 適用（5–480）。",
  "Expected Labels (one per line)": "預期標籤（每行一個）",
  "Tape Action Settings (23)": "磁帶動作設定（23）",
  "Pre-Roll Duration (seconds)": "預捲持續時間（秒）",
  "Post-Roll Duration (seconds)": "後捲持續時間（秒）",
  "Discontinuity Threshold": "不連續閾值",
  "Discontinuity Cooldown": "不連續冷卻",
  "Discontinuity Cooldown (seconds)": "不連續冷卻（秒）",
  "Create New File on Discontinuity": "不連續時建立新檔案",
  "Abort on Discontinuity": "不連續時中止",
  "Ignore Frames When Servo Is Not Locked": "伺服未鎖定時忽略影格",
  "Create New File When Servo Relocks": "伺服重新鎖定時建立新檔案",
  "Use Duration Over Markout": "使用持續時間優先於結束標記",
  "Treat Input as Progressive": "將輸入視為逐行掃描",
  "RS422 Time Code Delay (frames, -3..+3)": "RS422 時間碼延遲（影格，-3..+3）",
  "Rewind Tape": "倒帶",
  "Stitch Clips": "拼接片段",
  "Stitch Clip Base Name": "拼接片段基底名稱",
  "Stitch Behavior": "拼接行為",
  "Direct Convert": "直接轉換",
  "Allow Secondary Output to be Disabled": "允許停用次要輸出",
  "Disable Tape Reel Name": "停用磁帶卷名稱",
  "Ignore Discontinuity": "忽略不連續",
  "Stop At End Of Tape": "磁帶結束時停止",
  "Time Code Burn-in Filter": "時間碼燒錄濾鏡",
  "Time Code Burn-in Filter (enable)": "時間碼燒錄濾鏡（啟用）",
  "X Position (0–4096 px)": "X 位置（0–4096 px）",
  "Y Position (0–2160 px)": "Y 位置（0–2160 px）",
  "Font Size (6–120 px)": "字型大小（6–120 px）",
  "Text Color": "文字顏色",
  "Background Color": "背景顏色",
  "Timecode Transparency (0–1)": "時間碼透明度（0–1）",
  "Preview Media Input (local path)": "預覽媒體輸入（本機路徑）",
  "Burn-in Output (optional path)": "燒錄輸出（選用路徑）",
  "Burn-in Timecode Text": "燒錄時間碼文字",
  "Render Burn-in": "產生燒錄",
  "POST /api/burn-in/render (ffmpeg drawtext)": "POST /api/burn-in/render（ffmpeg drawtext）",
  "Save action": "儲存動作",
  "POST /api/workflows": "POST /api/workflows",
  "Output Configurations": "輸出設定",
  "new template": "新範本",
  "Persisted Output Configuration templates (": "已儲存的輸出設定範本（",
  "). Workflows and individual outputs can reference a template id.": "）。工作流程與個別輸出可參照範本 ID。",
  "Config Name": "設定名稱",
  "Container": "容器",
  "mxf": "mxf",
  "mov": "mov",
  "mp4": "mp4",
  "ts": "ts",
  "m2ts": "m2ts",
  "mpegts": "mpegts",
  "avi": "avi",
  "mimir": "mimir",
  "Video Codec": "視訊編碼",
  "Video Bitrate": "視訊位元率",
  "Resolution (WIDTHxHEIGHT)": "解析度（寬x高）",
  "Audio Codec": "音訊編碼",
  "Audio Bitrate": "音訊位元率",
  "Audio Channels": "音訊聲道",
  "Create Template": "建立範本",
  "Cancel edit": "取消編輯",
  "POST /api/output-templates": "POST /api/output-templates",
  "Legacy Inline Configurations": "舊版內嵌設定",
  "No workflows with legacy configurations": "沒有含舊版設定的工作流程",
  "Clear legacy list after conversion": "轉換後清除舊版清單",
  "Convert to Templates": "轉換為範本",
  "Older workflows may keep an inline": "較舊的工作流程可能保留內嵌的",
  "list. Convert it into reusable templates here; matching outputs are linked to the templates and stay in sync with later template edits.": "清單。在此將其轉換為可重複使用的範本；相符的輸出會連結至範本，並在日後編輯範本時保持同步。",
  "Templates": "範本",
  "0 templates": "0 個範本",
  "ID": "ID",
  "Video": "視訊",
  "Bitrate": "位元率",
  "Resolution": "解析度",
  "Audio": "音訊",
  "Manage": "管理",
  "No output templates yet. Create one above.": "尚無輸出範本。請在上方建立。",
  "New channel": "新頻道",
  "Create channel": "建立頻道",
  "Posts JSON to": "以 JSON 提交至",
  "Form": "表單",
  "Raw JSON": "原始 JSON",
  "Actions": "動作",
  "Push": "推送",
  "Deploy": "部署",
  "Outputs (JSON array)": "輸出（JSON 陣列）",
  "Kinds: Mimir, HLS, DASH, S3Push, S3Deploy, File. A Capture workflow needs at least one output.": "類型：Mimir、HLS、DASH、S3Push、S3Deploy、File。擷取工作流程至少需要一個輸出。",
  "Workflow document (JSON)": "工作流程文件（JSON）",
  "Sent verbatim to": "原樣傳送至",
  "Create workflow": "建立工作流程",
  "Validated by the server: unique name, trigger, actions, outputs.": "由伺服器驗證：唯一名稱、觸發器、動作、輸出。",
  "Workflows": "工作流程",
  "0 workflows": "0 個工作流程",
  "Loading workflows…": "正在載入工作流程…",
  "Jobs": "作業",
  "0 jobs": "0 個作業",
  "Job ID": "作業 ID",
  "Base name": "基底名稱",
  "Recording": "錄製中",
  "Loading jobs…": "正在載入作業…",
  "Tape workflows are workflow documents with the": "磁帶工作流程是包含",
  "action. Create or edit one here, run it through": "動作的工作流程文件。在此建立或編輯，透過以下方式執行",
  ", and follow the jobs it creates.": "，並追蹤其建立的作業。",
  "0 tape workflows": "0 個磁帶工作流程",
  "New Tape workflow": "新磁帶工作流程",
  "create": "建立",
  "Outputs (JSON array, optional)": "輸出（JSON 陣列，選用）",
  "Kinds: Mimir, HLS, DASH, S3Push, S3Deploy, File. Tape workflows are saved with actions [\"Tape\"].": "類型：Mimir、HLS、DASH、S3Push、S3Deploy、File。磁帶工作流程以 actions [\"Tape\"] 儲存。",
  "Create Tape workflow": "建立磁帶工作流程",
  "POST /api/workflows with actions [\"Tape\"].": "以 actions [\"Tape\"] 呼叫 POST /api/workflows。",
  "Tape workflows": "磁帶工作流程",
  "Loading tape workflows…": "正在載入磁帶工作流程…",
  "Tape jobs": "磁帶作業",
  "Jobs on channels created by Tape workflows (": "由磁帶工作流程建立的頻道上的作業（",
  "Loading tape jobs…": "正在載入磁帶作業…",
  "Clip Log": "片段記錄",
  "No tape selected": "未選取磁帶",
  "Set Clip Order": "設定片段順序",
  "Capture Clips": "擷取片段",
  "Whole Tape Capture": "整卷磁帶擷取",
  "Export EDL": "匯出 EDL",
  "Import EDL": "匯入 EDL",
  "EDL columns: Tape Name, Clip Name, Mark In, Mark Out": "EDL 欄位：磁帶名稱、片段名稱、入點、出點",
  "Resume": "繼續",
  "End Tape / Next Tape": "結束磁帶／下一卷磁帶",
  "Cancel Run": "取消執行",
  "Tapes": "磁帶",
  "0 tapes": "0 卷磁帶",
  "New Tape Name": "新磁帶名稱",
  "New Tape": "新磁帶",
  "Clips": "片段",
  "No tapes yet. Configure a tape above.": "尚無磁帶。請在上方設定磁帶。",
  "Clip panel": "片段面板",
  "new clip": "新片段",
  "Clip Name": "片段名稱",
  "Mark In": "入點",
  "Mark Out": "出點",
  "Duration (seconds)": "持續時間（秒）",
  "Duration Lock": "持續時間鎖定",
  "Metadata": "中繼資料",
  "Log": "記錄",
  "Save Clip": "儲存片段",
  "New Clip": "新片段",
  "POST /api/tape/clips": "POST /api/tape/clips",
  "Clips On Tape": "磁帶上的片段",
  "0 clips": "0 個片段",
  "Order": "順序",
  "Duration": "持續時間",
  "Lock": "鎖定",
  "Captured": "已擷取",
  "No clips yet for the selected tape.": "選取的磁帶尚無片段。",
  "Preview Player": "預覽播放器",
  "VTR idle": "VTR 閒置",
  "Source Display": "來源顯示",
  "Cue 01:00:00;00": "提示 01:00:00;00",
  "Source Lock: unlocked": "來源鎖定：未鎖定",
  "TAPE IN": "磁帶入",
  "LOCAL": "本機",
  "NO RS422": "無 RS422",
  "Alarm: clear": "警報：清除",
  "Log Clip": "記錄片段",
  "Rewind": "倒帶",
  "Step Backward": "逐步倒退",
  "Stop": "停止",
  "Step Forward": "逐步前進",
  "Play": "播放",
  "Fast Forward": "快轉",
  "Shortcuts": "快速鍵",
  "Shortcuts: i Mark In · o Mark Out · p Log Clip · j Rewind · [ Step Backward · k Stop · ] Step Forward · Space Play · l Fast Forward. Click Clip Log timecode fields and press Enter to commit; Esc cancels.": "快速鍵：i 入點 · o 出點 · p 記錄片段 · j 倒帶 · [ 逐步倒退 · k 停止 · ] 逐步前進 · 空白鍵 播放 · l 快轉。點選片段記錄時間碼欄位並按 Enter 確認；Esc 取消。",
  "Video / Audio details": "視訊／音訊詳細資料",
  "Select a tape or channel to preview media details.": "選取磁帶或頻道以預覽媒體詳細資料。",
  "Source definitions, source kinds and OpenCapture defaults, Live Stores, persisted settings and trigger reference.": "來源定義、來源類型與 OpenCapture 預設值、即時儲存區、已儲存設定與觸發器參考。",
  "0 kinds": "0 種",
  "SRT defaults": "SRT 預設值",
  "normative": "規範",
  "Source definitions": "來源定義",
  "0 saved": "已儲存 0 個",
  "Saved definitions from": "已儲存的定義，來自",
  ". Edit loads a definition into its Configure Source form below; Delete removes it with": "。編輯會將定義載入下方的設定來源表單；刪除則透過以下方式移除：",
  "Kind": "類型",
  "Config": "設定",
  "No saved source definitions yet. Create one under Configure Source.": "尚無已儲存的來源定義。請在設定來源下建立。",
  "Source types": "來源類型",
  "Configure Source": "設定來源",
  "Each form is generated from the kind's": "每個表單產生自該類型的",
  "in": "於",
  ". Enter a name, adjust the config and save to create a definition (": "。輸入名稱、調整設定並儲存以建立定義（",
  ") or update the one loaded with Edit (": "），或更新透過編輯載入的定義（",
  "). SRT tuning must satisfy flow control × 1472 > buffer size.": "）。SRT 調校必須滿足流量控制 × 1472 > 緩衝區大小。",
  "Advanced Mode": "進階模式",
  "Loading source fields…": "正在載入來源欄位…",
  "GET/POST /api/settings": "GET/POST /api/settings",
  "Persisted console settings. Thresholds follow": "已儲存的控制台設定。閾值遵循",
  "(1–100, warning lower than critical) and drive the Live Stores": "（1–100，警告低於嚴重）並驅動即時儲存區的",
  "Live Stream URL": "即時串流 URL",
  "HTTP or HTTPS URL of the managed OpenCapture Stream app; default port 8089.": "受管理 OpenCapture Stream 應用程式的 HTTP 或 HTTPS URL；預設連接埠 8089。",
  "Storage thresholds": "儲存閾值",
  "Warning threshold (% used)": "警告閾值（使用率 %）",
  "Critical threshold (% used)": "嚴重閾值（使用率 %）",
  "Job expiry (hours)": "作業到期（小時）",
  "0 disables job expiry.": "0 會停用作業到期。",
  "Network": "網路",
  "RTMP listener port": "RTMP 監聽連接埠",
  "Typed network setting; default 1935.": "具型別的網路設定；預設 1935。",
  "Preview port range start": "預覽連接埠範圍起始",
  "Default 1024.": "預設 1024。",
  "Preview port range end": "預覽連接埠範圍結束",
  "Default 65534; must be ≥ range start.": "預設 65534；必須 ≥ 範圍起始。",
  "Save settings": "儲存設定",
  "Changes apply to the Live Stream link, Live Stores state, job expiry and network settings.": "變更會套用至即時串流連結、即時儲存區狀態、作業到期與網路設定。",
  "Record confirmations": "錄製確認",
  "Confirmation prompts apply to manual start/stop actions. Immediate ganged start/stop gates disable the matching Channel Previews toolbar buttons and Gang menu items.": "確認提示適用於手動開始／停止動作。立即聯動開始／停止閘門會停用對應的頻道預覽工具列按鈕與聯動選單項目。",
  "Prompt for Confirmation Before Starting Recordings": "開始錄製前提示確認",
  "Prompt for Confirmation Before Stopping Recordings": "停止錄製前提示確認",
  "Enable Immediate Ganged Start": "啟用立即聯動開始",
  "Enable Immediate Ganged Stop": "啟用立即聯動停止",
  "Save preferences": "儲存偏好設定",
  "Notification Settings": "通知設定",
  "host metrics": "主機度量",
  "Resource warning thresholds (percent). Warnings are informational and never block recording. GPU rows appear when a GPU is detected or reported.": "資源警告閾值（百分比）。警告僅供參考，絕不會阻擋錄製。偵測到或回報 GPU 時會顯示 GPU 列。",
  "Enable System Resource Notifications": "啟用系統資源通知",
  "File Drive": "檔案磁碟機",
  "Disk usage thresholds": "磁碟使用率閾值",
  "High Disk Usage Threshold (%)": "高磁碟使用率閾值（%）",
  "Critical Disk Usage Threshold (%)": "嚴重磁碟使用率閾值（%）",
  "CPU utilization thresholds (max 112%)": "CPU 使用率閾值（最高 112%）",
  "High CPU Usage Threshold (%)": "高 CPU 使用率閾值（%）",
  "Critical CPU Usage Threshold (%)": "嚴重 CPU 使用率閾值（%）",
  "GPU thresholds": "GPU 閾值",
  "High GPU Utilization Threshold (%)": "高 GPU 使用率閾值（%）",
  "Critical GPU Utilization Threshold (%)": "嚴重 GPU 使用率閾值（%）",
  "High GPU Memory Threshold (%)": "高 GPU 記憶體閾值（%）",
  "Critical GPU Memory Threshold (%)": "嚴重 GPU 記憶體閾值（%）",
  "Memory and NIC thresholds": "記憶體與 NIC 閾值",
  "High Memory Usage Threshold (%)": "高記憶體使用率閾值（%）",
  "Critical Memory Usage Threshold (%)": "嚴重記憶體使用率閾值（%）",
  "High NIC Utilization Threshold (%)": "高 NIC 使用率閾值（%）",
  "Critical NIC Utilization Threshold (%)": "嚴重 NIC 使用率閾值（%）",
  "Save notification settings": "儲存通知設定",
  "Loading resource status…": "正在載入資源狀態…",
  "Service ports & endpoints": "服務連接埠與端點",
  "documented reference": "文件參考",
  "Endpoint": "端點",
  "Port / value": "連接埠／值",
  "Notes": "備註",
  "REST API service": "REST API 服務",
  "Live workflow REST service": "即時工作流程 REST 服務",
  "Source Manager web app": "來源管理員網頁應用程式",
  "Default group port number": "預設群組連接埠號碼",
  "Preview ports": "預覽連接埠",
  "Default preview port range": "預設預覽連接埠範圍",
  "RTMP listener": "RTMP 監聽器",
  "Default RTMP listener port": "預設 RTMP 監聽連接埠",
  "NMOS": "NMOS",
  "Registry API version · Node Port · Connection Port (IS-05)": "登錄 API 版本 · 節點連接埠 · 連線連接埠（IS-05）",
  "Default Live Stream web-app port (managed by OpenCapture Stream)": "預設即時串流網頁應用程式連接埠（由 OpenCapture Stream 管理）",
  "Web Service trigger": "Web 服務觸發器",
  "Default per-workflow port; 16 queued jobs per host": "每個工作流程的預設連接埠；每台主機 16 個佇列作業",
  "Recurring Segment trigger": "週期分段觸發器",
  "Default per-workflow port": "每個工作流程的預設連接埠",
  "Documented reference values. The embedded OpenCapture console is served on the": "文件參考值。內嵌的 OpenCapture 控制台提供於",
  "port.": "連接埠。",
  "OpenCapture storage rules": "OpenCapture 儲存規則",
  "Documented storage defaults implemented by": "由以下模組實作的文件儲存預設值：",
  ". Live threshold values come from System Settings.": "。即時閾值來自系統設定。",
  "Default Live Store drive": "預設即時儲存磁碟機",
  "High disk usage threshold (warning)": "高磁碟使用率閾值（警告）",
  "90% used": "已使用 90%",
  "Critical disk usage threshold": "嚴重磁碟使用率閾值",
  "98% used": "已使用 98%",
  "Default job expiration": "預設作業到期",
  "24 hours (0 disables expiry)": "24 小時（0 停用到期）",
  "Store types": "儲存區類型",
  "Live · File": "即時 · 檔案",
  "Alias path type": "別名路徑類型",
  "UNC path to the same location": "指向相同位置的 UNC 路徑",
  "Validation rules": "驗證規則",
  "storage::validate_*": "storage::validate_*",
  "Name & Location": "名稱與位置",
  "are required for every Live Store and names are unique.": "為每個即時儲存區的必填欄位，且名稱必須唯一。",
  "Alias:": "別名：",
  "optional. When an alias is configured, both": "選用。設定別名時，",
  "and": "與",
  "must be UNC paths (": "必須都是 UNC 路徑（",
  "). A drive letter in either field is rejected because media recycling would stop working.": "）。任一欄位使用磁碟機代號會被拒絕，因為媒體回收將停止運作。",
  "Thresholds:": "閾值：",
  "warning and critical percentages must be 1–100 with warning < critical. Used space at or above a threshold crosses it (≥90% warning, ≥98% critical).": "警告與嚴重百分比必須為 1–100，且警告 < 嚴重。使用空間等於或高於閾值即跨越它（≥90% 警告，≥98% 嚴重）。",
  "Job expiry:": "作業到期：",
  "a job at or beyond the expiry age (default 24 hours) is expired; 0 disables expiry.": "作業達到或超過到期時間（預設 24 小時）即為到期；0 停用到期。",
  "Add Live Store": "新增即時儲存區",
  "POST /api/stores": "POST /api/stores",
  "Create or edit a store with name, location, optional UNC alias, reported disk usage and a cleanup policy (per-store expiry override, automatic cleanup, bounded batch limit and purge policy). Editing sends": "以名稱、位置、選用 UNC 別名、回報的磁碟使用率與清理原則（每儲存區到期覆寫、自動清理、有界批次上限與清除原則）建立或編輯儲存區。編輯會傳送",
  "Location": "位置",
  "Alias (optional, UNC when set)": "別名（選用，設定時須為 UNC）",
  "Disk used % (reported)": "磁碟使用率 %（回報值）",
  "0–100; classified as Ok / Warning / Critical.": "0–100；分類為 Ok / Warning / Critical。",
  "Store enabled": "啟用儲存區",
  "Cleanup policy": "清理原則",
  "Job expiry override": "作業到期覆寫",
  "Inherit global setting": "繼承全域設定",
  "Disable expiry (0 hours)": "停用到期（0 小時）",
  "Custom hours": "自訂小時數",
  "Inherit uses System Settings job expiry; 0 hours disables expiry for this store.": "繼承會使用系統設定的作業到期；0 小時停用此儲存區的到期。",
  "Custom expiry hours (0–8760)": "自訂到期小時數（0–8760）",
  "Cleanup batch limit (1–1000)": "清理批次上限（1–1000）",
  "Purge policy": "清除原則",
  "ExpiredOnly — purge expired terminal jobs only": "ExpiredOnly — 僅清除已到期的終止作業",
  "OldestFirst — also purge oldest terminal jobs at Critical usage": "OldestFirst — 嚴重使用率時亦清除最舊的終止作業",
  "Run automatic cleanup on scheduler ticks": "在排程器滴答時執行自動清理",
  "Add Store": "新增儲存區",
  "Validated by": "驗證依據",
  ": name/location required; alias requires both paths to be UNC; batch limit 1–1000.": "：名稱／位置必填；別名要求兩個路徑皆為 UNC；批次上限 1–1000。",
  "Stores list": "儲存區清單",
  "0 stores": "0 個儲存區",
  "Alias": "別名",
  "Used %": "使用率 %",
  "Disk state": "磁碟狀態",
  "Policy": "原則",
  "Cleanup runs": "清理執行次數",
  "No Live Stores yet. Add one above.": "尚無即時儲存區。請在上方新增。",
  "Store status & cleanup": "儲存區狀態與清理",
  "select a store": "選取儲存區",
  "Select": "選取",
  "on a store to load": "以載入",
  "Preview": "預覽",
  "for a": "以進行",
  "cleanup selection, or": "清理選取，或",
  "Cleanup": "清理",
  "to purge eligible terminal job records through": "以透過以下端點清除符合條件的終止作業記錄：",
  ". Cleanup removes terminal job history only; files on disk are not deleted.": "。清理僅移除終止作業歷程；磁碟上的檔案不會被刪除。",
  "No store selected.": "未選取儲存區。",
  "Cleanup time": "清理時間",
  "Mode": "模式",
  "Purged": "已清除",
  "Expired": "已到期",
  "Pressure": "壓力",
  "Remaining terminal": "剩餘終止作業",
  "Batch limit": "批次上限",
  "5 trigger kinds": "5 種觸發器",
  "Trigger kinds recognized by the OpenCapture capture engine (": "OpenCapture 擷取引擎可辨識的觸發器類型（",
  "), with documented settings and OpenCapture defaults. Per-workflow trigger settings are chosen when creating a workflow or channel.": "），具有文件化設定與 OpenCapture 預設值。每個工作流程的觸發器設定在建立工作流程或頻道時選擇。",
  "Operator starts and stops recording directly from the Live Capture workbench.": "操作員直接從即時擷取工作台開始與停止錄製。",
  "Extra settings": "額外設定",
  "None": "無",
  "Start": "開始",
  "Workbench Record → Record dialog": "工作台錄製 → 錄製對話框",
  "Workbench Stop / Complete": "工作台停止／完成",
  "Works with": "搭配",
  "Live schedule events": "即時排程事件",
  "SCTE-104 VANC events start and stop capture; unique file per event.": "SCTE-104 VANC 事件會開始與停止擷取；每個事件使用唯一檔案。",
  "Start Preroll": "開始預捲",
  "Enable + frames": "啟用 + 影格",
  "Stop Preroll": "停止預捲",
  "Select Rules File": "選取規則檔案",
  "SCTE-104 rules XML": "SCTE-104 規則 XML",
  "Allow Manual Stop": "允許手動停止",
  "Checkbox; otherwise channel status is read-only": "核取方塊；否則頻道狀態為唯讀",
  "Time-Shift": "時移",
  "10 s buffer required": "需要 10 秒緩衝區",
  "Default rule": "預設規則",
  "Start type 3 or 0x10 (16); Stop type 1 or 0x11 (17) matched by Event ID": "開始類型 3 或 0x10（16）；停止類型 1 或 0x11（17）依事件 ID 比對",
  "Recurring Segment": "週期分段",
  "Repeats fixed-duration capture segments: 5–480 min (5 minutes to 8 hours).": "重複固定時長的擷取分段：5–480 分鐘（5 分鐘至 8 小時）。",
  "Segment Duration": "分段持續時間",
  "5–480 min; choices 5 | 10 | 15 | 20 | 30 min · 1 | 2 | 3 | 4 | 6 | 8 h": "5–480 分鐘；選項 5 | 10 | 15 | 20 | 30 分 · 1 | 2 | 3 | 4 | 6 | 8 小時",
  "OpenCapture default": "OpenCapture 預設值",
  "60 min when omitted by a channel request": "頻道請求省略時為 60 分鐘",
  "Port": "連接埠",
  "19000 default; unique per workflow": "預設 19000；每個工作流程唯一",
  "Duration Calculation Method": "持續時間計算方式",
  "Midnight | Timecode | Duration": "午夜 | 時間碼 | 持續時間",
  "Begin Recording on Workflow Activation": "工作流程啟用時開始錄製",
  "Checkbox": "核取方塊",
  "File count naming": "檔案計數命名",
  "Enable File Count Naming Pattern + number of digits in file name": "啟用檔案計數命名模式 + 檔名數字位數",
  "CalDAV Calendar": "CalDAV 行事曆",
  "Calendar events schedule capture: 15 min minimum, 9 h maximum — 15 min–9 h (auto-stop).": "行事曆事件排程擷取：最短 15 分鐘，最長 9 小時 — 15 分鐘–9 小時（自動停止）。",
  "Calendar": "行事曆",
  "CalDAV calendar URL": "CalDAV 行事曆 URL",
  "Username / Password": "使用者名稱／密碼",
  "Calendar sign-in credentials": "行事曆登入認證",
  "Send Calendar Status Notification Emails": "傳送行事曆狀態通知電子郵件",
  "Allow Manual Control": "允許手動控制",
  "Queue window": "佇列視窗",
  "1 hour": "1 小時",
  "Timecode Source": "時間碼來源",
  "Computer Clock or Source": "電腦時鐘或來源",
  "Web Service": "Web 服務",
  "REST-triggered jobs through the per-workflow Web Service API.": "透過每個工作流程的 Web 服務 API 觸發 REST 作業。",
  "17000 default; unique per workflow": "預設 17000；每個工作流程唯一",
  "Reserved ports": "保留連接埠",
  "8083, 8084, 8089, 8090, 15000, 18000 (do not use; trigger fails silently)": "8083、8084、8089、8090、15000、18000（請勿使用；觸發器會靜默失敗）",
  "Queue limit": "佇列上限",
  "16 queued jobs per host": "每台主機 16 個佇列作業",
  "Create Metadata Log": "建立中繼資料記錄",
  "Checkbox; frame numbers, timecode and RS-422 status": "核取方塊；影格編號、時間碼與 RS-422 狀態",
  "Checkbox; manual stop clears the queue": "核取方塊；手動停止會清除佇列",
  "Trigger Manager": "觸發器管理員",
  "GET/POST /api/triggers": "GET/POST /api/triggers",
  "Create, edit, enable/disable, delete and test persisted triggers. Triggers bind to a real capture channel; test evaluations run deterministically against the engine (dry run by default, or apply the real start/stop/queue transition with": "建立、編輯、啟用／停用、刪除與測試已儲存的觸發器。觸發器繫結至真實擷取頻道；測試評估會以確定性方式針對引擎執行（預設為試運行，或使用以下選項套用真實的開始／停止／佇列轉換：",
  "Apply to engine": "套用至引擎",
  "). Every evaluation is recorded in trigger metrics and the newest 20 audit entries.": "）。每次評估都會記錄在觸發器度量與最新 20 筆稽核項目中。",
  "Trigger name": "觸發器名稱",
  "Trigger kind": "觸發器類型",
  "Trigger enabled": "啟用觸發器",
  "DAI rules XML": "DAI 規則 XML",
  "Must contain <triggers> with at least one <rule>; parsed by": "必須包含 <triggers> 且至少有一個 <rule>；由以下函式解析：",
  "Recurring Segment settings": "週期分段設定",
  "Segment minutes (5–480)": "分段分鐘數（5–480）",
  "Begin recording on workflow activation": "工作流程啟用時開始錄製",
  "CalDAV settings": "CalDAV 設定",
  "Calendar URL": "行事曆 URL",
  "Event duration (15–540 minutes)": "事件持續時間（15–540 分鐘）",
  "Allow manual control": "允許手動控制",
  "Web Service settings": "Web 服務設定",
  "Port (1–65535, not reserved)": "連接埠（1–65535，非保留）",
  "Reserved ports: 8083, 8084, 8089, 8090, 15000, 18000. Ports must be unique across Web Service triggers.": "保留連接埠：8083、8084、8089、8090、15000、18000。連接埠在 Web 服務觸發器間必須唯一。",
  "Create trigger": "建立觸發器",
  ": unique name/port, channel must exist, kind-specific config bounds.": "：唯一名稱／連接埠、頻道必須存在、各類型設定範圍。",
  "Persisted triggers": "已儲存的觸發器",
  "0 triggers": "0 個觸發器",
  "Metrics": "度量",
  "No persisted triggers yet. Create one above.": "尚無已儲存的觸發器。請在上方建立。",
  "Test trigger": "測試觸發器",
  "dry run": "試運行",
  "Build a deterministic evaluation input for": "建置確定性評估輸入以呼叫",
  ". Leave": "。保持",
  "off for a side-effect-free prediction; enable it to perform the real channel/job transition.": "關閉以進行無副作用的預測；啟用則執行真實的頻道／作業轉換。",
  "Run test": "執行測試",
  "Close test": "關閉測試",
  "Trigger metrics & audit": "觸發器度量與稽核",
  "No trigger selected.": "未選取觸發器。",
  "Time": "時間",
  "Outcome": "結果",
  "Matched": "已比對",
  "Applied": "已套用",
  "Channel state": "頻道狀態",
  "Job": "作業",
  "Reason": "原因",
  "Input": "輸入",
  "DAI rules & match": "DAI 規則與比對",
  "POST /api/dai/rules/parse · /api/dai/match": "POST /api/dai/rules/parse · /api/dai/match",
  "Paste SCTE-104 rules XML, parse it into": "貼上 SCTE-104 規則 XML，將其解析為",
  "JSON, or feed one marker (segmentation type id + event id) to": "JSON，或將一個標記（分段類型 ID + 事件 ID）饋送至",
  "Rules XML": "規則 XML",
  "Segmentation type id": "分段類型 ID",
  "Event id": "事件 ID",
  "Parse rules": "解析規則",
  "Match marker": "比對標記",
  "Create, edit and remove Group Portal groups (": "建立、編輯與移除群組入口群組（",
  ") with portal address, port (default 8084) and users with roles.": "），包含入口位址、連接埠（預設 8084）與具角色的使用者。",
  "Export groups": "匯出群組",
  "Import groups": "匯入群組",
  "0 groups": "0 個群組",
  "New Group": "新群組",
  "Group name": "群組名稱",
  "Address": "位址",
  "Probe Mode": "探測模式",
  "tcp (connect only)": "tcp（僅連線）",
  "auto (HTTP /health → WebSocket /live/Test → TCP fallback)": "auto（HTTP /health → WebSocket /live/Test → TCP 後備）",
  "http (GET /health)": "http（GET /health）",
  "websocket (GET /live/Test upgrade)": "websocket（GET /live/Test 升級）",
  "Probe Poll Interval (seconds)": "探測輪詢間隔（秒）",
  "0 disables periodic polling; 5–3600 enables background probes.": "0 停用週期輪詢；5–3600 啟用背景探測。",
  "Users (one per line:": "使用者（每行一個：",
  "Roles: Administrator, Operator, Scheduler, Monitor. A bare user name defaults to Operator.": "角色：Administrator、Operator、Scheduler、Monitor。僅使用者名稱時預設為 Operator。",
  "Create group": "建立群組",
  "Saved via": "儲存方式",
  "or": "或",
  "Groups": "群組",
  "Users": "使用者",
  "No groups yet. Create one above.": "尚無群組。請在上方建立。",
  "Group Details": "群組詳細資料",
  "no group selected": "未選取群組",
  "Details": "詳細資料",
  "on a group row to inspect connection, authentication and redundancy status, systems, extra servers, inactive specifications and manage users. Licensing is not applicable in this open-source build.": "以檢視連線、認證與備援狀態、系統、額外伺服器、停用規格並管理使用者。此開源版本不適用授權。",
  "No group selected.": "未選取群組。",
  "The Live Stream web app is managed by": "即時串流網頁應用程式由",
  "OpenCapture Stream": "OpenCapture Stream",
  "as a separate service; this console stores its address as": "作為獨立服務管理；此控制台將其位址儲存為",
  "and opens it from here.": "並從此處開啟。",
  "Live Stream link": "即時串流連結",
  "managed by OpenCapture Stream": "由 OpenCapture Stream 管理",
  "OpenCapture Stream runs the Live Stream workspace; this console does not host it. Open the configured URL in a new tab.": "OpenCapture Stream 執行即時串流工作區；此控制台不託管它。請在新分頁開啟設定的 URL。",
  "Open Live Stream": "開啟即時串流",
  "Opens": "開啟",
  "in a new tab.": "於新分頁。",
  "POST /api/settings": "POST /api/settings",
  "Default": "預設值",
  "(documented Live Stream web-app port). Only HTTP or HTTPS URLs are accepted.": "（文件化的即時串流網頁應用程式連接埠）。僅接受 HTTP 或 HTTPS URL。",
  "live_stream_url": "live_stream_url",
  "Full URL including scheme, host and optional port/path.": "完整 URL，包含配置、主機與選用連接埠／路徑。",
  "Save URL": "儲存 URL",
  "Stored in engine settings and returned by": "儲存於引擎設定並由以下端點回傳：",
  "SNMP view from": "SNMP 檢視，來自",
  ": scalars, live source table, notifications and status group.": "：純量、即時來源表、通知與狀態群組。",
  "Scalars": "純量",
  "Notifications": "通知",
  "Status group": "狀態群組",
  "0 OIDs": "0 個 OID",
  "OID": "OID",
  "Trap preview": "陷阱預覽",
  "POST /api/snmp/traps/preview": "POST /api/snmp/traps/preview",
  "Build a MIB notification event (": "建置 MIB 通知事件（",
  ") and preview its varbinds in MIB order. Catalog:": "）並依 MIB 順序預覽其 varbind。目錄：",
  "los — liveLossOfSignalEv": "los — liveLossOfSignalEv",
  "encoder — liveEncoderFailedEv": "encoder — liveEncoderFailedEv",
  "disk — liveDiskSpaceEv": "disk — liveDiskSpaceEv",
  "Server name": "伺服器名稱",
  "Subject (source / encoder)": "主旨（來源／編碼器）",
  "State (true/false or Low/Critical/Exhausted)": "狀態（true/false 或 Low/Critical/Exhausted）",
  "Timestamp (ms)": "時間戳（毫秒）",
  "Preview trap": "預覽陷阱",
  "Record": "錄製",
  "Start recording on this channel.": "在此頻道開始錄製。",
  "Channel Name(s)": "頻道名稱",
  "Primary Output Location": "主要輸出路徑",
  "Optional per-job override; empty uses the workflow / channel Primary Output.": "每個作業的選用覆寫；留空則使用工作流程／頻道的主要輸出。",
  "Secondary Output Location": "次要輸出路徑",
  "Active only when a secondary output is enabled for the channel.": "僅在頻道啟用次要輸出時有效。",
  "Base Name": "基底名稱",
  "Shown in the job name; applied to all selected channels.": "顯示於作業名稱；套用至所有選取的頻道。",
  "Timed Recording": "計時錄製",
  "Timed Recording is not active for Recurring Segment channels.": "週期分段頻道不啟用計時錄製。",
  "Start (Timecode)": "開始（時間碼）",
  "Stop (Timecode)": "停止（時間碼）",
  "Record Duration (ignores Stop)": "錄製持續時間（忽略停止）",
  "Disable Cue": "停用提示",
  "Timecode rule:": "時間碼規則：",
  "start ≤60 s in the past = immediate start; more than 60 s in the past = next day / +24 h. The Stop Mark-OUT frame is excluded and Record Duration overrides Stop.": "開始時間在過去 ≤60 秒 = 立即開始；過去超過 60 秒 = 隔日／+24 小時。停止出點影格不包含在內，且錄製持續時間優先於停止時間。",
  "Sends JSON to": "傳送 JSON 至",
  "with": "包含",
  ". Record All posts the same options to every selected channel. Output locations come from each workflow's outputs or the entered override.": "。全部錄製會將相同選項傳送至每個選取的頻道。輸出路徑來自各工作流程的輸出或輸入的覆寫。",
  "Cancel": "取消",
  "Channel Options": "頻道選項",
  "Channel options": "頻道選項",
  "Close": "關閉",
  "Save": "儲存",
  "Confirm": "確認",
  "Are you sure?": "您確定嗎？",
  "Capture the selected tape through a Tape workflow.": "透過磁帶工作流程擷取選取的磁帶。",
  "Tape Workflow": "磁帶工作流程",
  "Output Location": "輸出路徑",
  "Primary Output Configuration": "主要輸出設定",
  "Secondary Output Configuration": "次要輸出設定",
  "Disable Secondary Output": "停用次要輸出",
  "Multi-tape capture (wait for tape and press Resume between tapes)": "多磁帶擷取（在磁帶之間等待並按繼續）",
  "Requires clips on at least two tapes; the capture pauses in WaitingForTape until Resume is pressed for the next tape.": "需要至少兩卷磁帶上的片段；擷取會暫停於 WaitingForTape，直到按下繼續以處理下一卷磁帶。",
  "Clip Stitch Order": "片段拼接順序",
  "Order the clips on the selected tape; the stitched output starts at the timecode override.": "排序選取磁帶上的片段；拼接輸出會從時間碼覆寫開始。",
  "Defaults to 01:00:00;00 when the Tape action override is not enabled.": "未啟用磁帶動作覆寫時預設為 01:00:00;00。",
  "Save order": "儲存順序",
  "Paste CSV rows with columns Tape Name, Clip Name, Mark In, Mark Out. Missing tapes are created.": "貼上包含磁帶名稱、片段名稱、入點、出點欄位的 CSV 列。缺少的磁帶會自動建立。",
  "EDL CSV": "EDL CSV",
  "Import": "匯入",
  "Import Groups": "匯入群組",
  "Paste a groups.json export. Groups are merged by name unless Replace is selected.": "貼上 groups.json 匯出內容。除非選取取代，否則群組依名稱合併。",
  "groups.json": "groups.json",
  "Replace all existing groups": "取代所有現有群組",
  "OpenCapture console": "OpenCapture 控制台",
  "Embedded self-contained assets · health, version and the active workspace refresh every 2 s · API reference in": "內嵌自包含資源 · 健康狀態、版本與作用中工作區每 2 秒重新整理 · API 參考位於",
  "API health": "API 健康狀態",
  "API health: connecting": "API 健康狀態：連線中",
  "OpenCapture version": "OpenCapture 版本",
  "Interface language": "介面語言",
  "OpenCapture web apps": "OpenCapture 網頁應用程式",
  "Selection Panel views": "選擇面板檢視",
  "Channel Previews toolbar": "頻道預覽工具列",
  "Open the Record dialog for channels that are ready": "為就緒的頻道開啟錄製對話框",
  "Stop every channel that is currently recording": "停止所有目前正在錄製的頻道",
  "Gang channel menu": "聯動頻道選單",
  "Gang menu": "聯動選單",
  "Open Preferences and Notification Settings": "開啟偏好設定與通知設定",
  "Name Filter": "名稱篩選",
  "Filter by workflow name; * is a wildcard": "依工作流程名稱篩選；* 為萬用字元",
  "Clear the Channel Group filter": "清除頻道群組篩選",
  "Action editor tabs": "動作編輯器分頁",
  "Generate Variables": "產生變數",
  "Generate Variables for Tape": "為磁帶產生變數",
  "beside input if blank": "留空時使用輸入旁的",
  "Workflow input mode": "工作流程輸入模式",
  "Clip Log toolbar": "片段記錄工具列",
  "Open Clip Stitch Order dialog": "開啟片段拼接順序對話框",
  "Capture the clips on the selected tape": "擷取選取磁帶上的片段",
  "Capture the whole tape": "擷取整卷磁帶",
  "Export the clip list as CSV EDL": "將片段清單匯出為 CSV EDL",
  "Import a CSV EDL": "匯入 CSV EDL",
  "HH:MM:SS:FF (Mark-OUT excluded)": "HH:MM:SS:FF（不含出點）",
  "Derived or override": "衍生或覆寫",
  "Tape preview": "磁帶預覽",
  "VTR indicators": "VTR 指示器",
  "Audio meters": "音訊表",
  "VTR controls": "VTR 控制項",
  "Mark In (i)": "入點（i）",
  "Mark Out (o)": "出點（o）",
  "Log Clip (p)": "記錄片段（p）",
  "Rewind (j)": "倒帶（j）",
  "Step Backward ([)": "逐步倒退（[）",
  "Stop (k)": "停止（k）",
  "Step Forward (])": "逐步前進（]）",
  "Play (Space)": "播放（空白鍵）",
  "Fast Forward (l)": "快轉（l）",
  "VTR keyboard shortcuts": "VTR 鍵盤快速鍵",
  "Source Manager workspace": "來源管理員工作區",
  "Hide developer/advanced fields": "隱藏開發者／進階欄位",
  "Hide developer/reference sections and advanced fields": "隱藏開發者／參考區段與進階欄位",
  "Download all groups as groups.json": "將所有群組下載為 groups.json",
  "Import groups from groups.json": "從 groups.json 匯入群組",
  "Close Record dialog": "關閉錄製對話框",
  "Live Store location or Folder Address Book entry": "即時儲存區位置或資料夾通訊錄項目",
  "Secondary output location (optional)": "次要輸出路徑（選用）",
  "Optional job base name (same for Record All)": "選用作業基底名稱（全部錄製相同）",
  "Derived from Start / Stop": "衍生自開始／停止",
  "Close Channel Options dialog": "關閉頻道選項對話框",
  "Close confirmation dialog": "關閉確認對話框",
  "Close capture dialog": "關閉擷取對話框",
  "Defaults to the tape or clip name": "預設為磁帶或片段名稱",
  "Default configuration template": "預設設定範本",
  "Secondary configuration template": "次要設定範本",
  "Close Clip Stitch Order dialog": "關閉片段拼接順序對話框",
  "Close EDL Import dialog": "關閉 EDL 匯入對話框",
  "Close group import dialog": "關閉群組匯入對話框",
  "A Capture workflow needs at least one output (Primary Output).": "擷取工作流程至少需要一個輸出（主要輸出）。",
  "A user name is required in line \"{0}\".": "第 \"{0}\" 行需要使用者名稱。",
  "Active audio pair": "作用中音訊對",
  "Add field": "新增欄位",
  "Add User": "新增使用者",
  "Add user failed — {0}": "新增使用者失敗 — {0}",
  "Administrator": "管理員",
  "All Channels": "所有頻道",
  "All channels on this host": "此主機上的所有頻道",
  "already existed,": "已存在，",
  "AMWA IS-04 Query API version": "AMWA IS-04 查詢 API 版本",
  "AMWA IS-05 connection port 1–65535": "AMWA IS-05 連線連接埠 1–65535",
  "Analog LTC": "類比 LTC",
  "and its clips": "及其片段",
  "API degraded": "API 降級",
  "API health:": "API 健康狀態：",
  "API healthy": "API 正常",
  "API unreachable": "API 無法連線",
  "Apply to engine (real transition; off = dry run)": "套用至引擎（真實轉換；關閉 = 試運行）",
  "Audio Channels (1–8)": "音訊聲道（1–8）",
  "Audio Channels must be a whole number 1–16.": "音訊聲道必須是 1–16 的整數。",
  "Audio Details": "音訊詳細資料",
  "Audio Mapping": "音訊對應",
  "Audio Meters and Controls": "音訊表與控制項",
  "Audio Meters and Controls (up to 8 pairs, one pair audible at a time)": "音訊表與控制項（最多 8 對，一次僅一對可聽）",
  "Audio muted.": "音訊已靜音。",
  "Audio pair": "音訊對",
  "Audio source:": "音訊來源：",
  "Audio unmuted.": "音訊已取消靜音。",
  "Audit": "稽核",
  "Authentication": "認證",
  "Automatic cleanup": "自動清理",
  "Awaiting...": "等候中…",
  "BaseName": "基底名稱",
  "below.": "下方。",
  "Black": "黑色",
  "Burn-in rendered to": "燒錄已產生至",
  "Capture run": "擷取執行",
  "Capture State": "擷取狀態",
  "Capture the clips on the selected tape in stitch order through a Tape workflow.": "依拼接順序透過磁帶工作流程擷取選取磁帶上的片段。",
  "Capture Whole Tape": "擷取整卷磁帶",
  "Channel #{0}": "頻道 #{0}",
  "Channel #{0} ·": "頻道 #{0} ·",
  "Channel name and source are required.": "頻道名稱與來源為必填。",
  "Channel Options for": "頻道選項：",
  "Channel Options —": "頻道選項 —",
  "channel(s) ganged": "個頻道已聯動",
  "channel(s) unganged.": "個頻道已取消聯動。",
  "Channels bound to source": "繫結至來源的頻道",
  "Channels with trigger": "具有觸發器的頻道",
  "Choose channels with the ganged checkboxes. Only channels in Waiting or Queued can start recording; the same base name, output locations and timing options are sent to every selected channel.": "使用聯動核取方塊選取頻道。僅 Waiting 或 Queued 的頻道可開始錄製；相同的基底名稱、輸出路徑與計時選項會傳送至每個選取的頻道。",
  "Clean Up": "清理",
  "Clean up Live Store?": "清理即時儲存區？",
  "Cleanup batch limit": "清理批次上限",
  "Cleanup batch limit must be an integer between 1 and 1000.": "清理批次上限必須是 1 到 1000 的整數。",
  "Cleanup failed — {0}": "清理失敗 — {0}",
  "Cleanup finished: {0} job(s) purged ({1} expired, {2} pressure), {3} terminal remaining.": "清理完成：已清除 {0} 個作業（{1} 個到期、{2} 個壓力），剩餘 {3} 個終止作業。",
  "Cleanup preview failed — {0}": "清理預覽失敗 — {0}",
  "Cleanup preview: {0} candidate(s) ({1} expired, {2} pressure), nothing removed.": "清理預覽：{0} 個候選（{1} 個到期、{2} 個壓力），未移除任何項目。",
  "Cleanup runs / total purged": "清理執行次數／總清除數",
  "Clip": "片段",
  "Clip #{0}": "片段 #{0}",
  "Clip Name is required.": "片段名稱為必填。",
  "Clip order updated.": "片段順序已更新。",
  "Clip panel reset for a new clip.": "片段面板已重設為新片段。",
  "Clip stitch order saved · timecode override": "片段拼接順序已儲存 · 時間碼覆寫",
  "Clip Stitch Override": "片段拼接覆寫",
  "Clips On": "片段位於",
  "Comma-separated inactive specifications recorded for this group.": "為此群組記錄的停用規格（逗號分隔）。",
  "Comma-separated server addresses added to this group for redundancy.": "為此群組新增的備援伺服器位址（逗號分隔）。",
  "Complete": "完成",
  "completed.": "已完成。",
  "Computer Clock": "電腦時鐘",
  "Config Name is required.": "設定名稱為必填。",
  "Configuration": "設定",
  "Configuration Name": "設定名稱",
  "Configuration Template": "設定範本",
  "Configuration template name": "設定範本名稱",
  "Configure Labels": "設定標籤",
  "Configure Source - NDI": "設定來源 - NDI",
  "Configure Source - RTMP": "設定來源 - RTMP",
  "Configure Source - SDI": "設定來源 - SDI",
  "Configure Source - SRT": "設定來源 - SRT",
  "Configure Source - ST 2110": "設定來源 - ST 2110",
  "Configure Source - Transport Stream": "設定來源 - Transport Stream",
  "Configured": "已設定",
  "Confirm start recording": "確認開始錄製",
  "Confirm stop recording": "確認停止錄製",
  "Connect System peer:": "連線系統對等端：",
  "Connection": "連線",
  "Connection Port": "連線連接埠",
  "Content-Type": "Content-Type",
  "Convert incoming video to 8-bit": "將輸入視訊轉換為 8 位元",
  "Could not load channels — {0}": "無法載入頻道 — {0}",
  "Could not load groups — {0}": "無法載入群組 — {0}",
  "Could not load jobs — {0}": "無法載入作業 — {0}",
  "Could not load Live Stores — {0}": "無法載入即時儲存區 — {0}",
  "Could not load output templates — {0}": "無法載入輸出範本 — {0}",
  "Could not load settings — {0}": "無法載入設定 — {0}",
  "Could not load SNMP view — {0}": "無法載入 SNMP 檢視 — {0}",
  "Could not load source definitions — {0}": "無法載入來源定義 — {0}",
  "Could not load source types — {0}": "無法載入來源類型 — {0}",
  "Could not load Tape Capture data — {0}": "無法載入磁帶擷取資料 — {0}",
  "Could not load trigger audit — {0}": "無法載入觸發器稽核 — {0}",
  "Could not load triggers — {0}": "無法載入觸發器 — {0}",
  "Could not load workflows — {0}": "無法載入工作流程 — {0}",
  "Create": "建立",
  "Create a channel to bind a tape source preview.": "建立頻道以繫結磁帶來源預覽。",
  "Create channel failed — {0}": "建立頻道失敗 — {0}",
  "Create one under": "請在以下位置建立：",
  "Create or select a tape first.": "請先建立或選取磁帶。",
  "Create or select a tape to manage clips.": "請建立或選取磁帶以管理片段。",
  "Create tape failed — {0}": "建立磁帶失敗 — {0}",
  "Create trigger failed — {0}": "建立觸發器失敗 — {0}",
  "Create workflow failed — {0}": "建立工作流程失敗 — {0}",
  "Current State": "目前狀態",
  "Current State:": "目前狀態：",
  "Custom expiry hours must be an integer between 0 and 8760.": "自訂到期小時數必須是 0 到 8760 的整數。",
  "Customization": "自訂",
  "Customize Parameters (Variables)": "自訂參數（變數）",
  "DAI rule(s).": "個 DAI 規則。",
  "Date": "日期",
  "default thresholds": "預設閾值",
  "Delete": "刪除",
  "Delete clip": "刪除片段",
  "Delete clip \"{0}\"": "刪除片段 \"{0}\"",
  "Delete clip failed — {0}": "刪除片段失敗 — {0}",
  "Delete clip?": "刪除片段？",
  "Delete group #{0}": "刪除群組 #{0}",
  "Delete group failed — {0}": "刪除群組失敗 — {0}",
  "Delete Live Store": "刪除即時儲存區",
  "Delete Live Store \"{0}\"? Its reported usage, policy and cleanup history are removed.": "刪除即時儲存區 \"{0}\"？其回報的使用率、原則與清理歷程將被移除。",
  "Delete Live Store failed — {0}": "刪除即時儲存區失敗 — {0}",
  "Delete Live Store?": "刪除即時儲存區？",
  "Delete output template \"{0}\"": "刪除輸出範本 \"{0}\"",
  "Delete output template \"{0}\"? Templates referenced by a workflow cannot be deleted.": "刪除輸出範本 \"{0}\"？被工作流程參照的範本無法刪除。",
  "Delete output template failed — {0}": "刪除輸出範本失敗 — {0}",
  "Delete output template?": "刪除輸出範本？",
  "Delete source definition #{0}": "刪除來源定義 #{0}",
  "Delete source definition failed — {0}": "刪除來源定義失敗 — {0}",
  "Delete tape": "刪除磁帶",
  "Delete tape \"{0}\"": "刪除磁帶 \"{0}\"",
  "Delete tape \"{0}\"? Deleting a tape deletes its clips.": "刪除磁帶 \"{0}\"？刪除磁帶會一併刪除其片段。",
  "Delete tape failed — {0}": "刪除磁帶失敗 — {0}",
  "Delete tape?": "刪除磁帶？",
  "Delete template": "刪除範本",
  "Delete trigger \"{0}\" (#{1})? Its metrics and audit history are removed.": "刪除觸發器 \"{0}\"（#{1}）？其度量與稽核歷程將被移除。",
  "Delete trigger failed — {0}": "刪除觸發器失敗 — {0}",
  "Delete trigger?": "刪除觸發器？",
  "Delete workflow #{0}": "刪除工作流程 #{0}",
  "deleted.": "已刪除。",
  "Disable": "停用",
  "disabled (0 hours)": "已停用（0 小時）",
  "Disabled: Enable Immediate Ganged Start is off in Preferences": "已停用：偏好設定中的「啟用立即聯動開始」已關閉",
  "Disabled: Enable Immediate Ganged Stop is off in Preferences": "已停用：偏好設定中的「啟用立即聯動停止」已關閉",
  "Disk": "磁碟",
  "Disk used": "磁碟使用率",
  "Disk used % must be a number between 0 and 100.": "磁碟使用率 % 必須是 0 到 100 的數字。",
  "Dismiss": "關閉",
  "Dismiss message": "關閉訊息",
  "Dismiss resource warning": "關閉資源警告",
  "Duration minutes (15–540, optional)": "持續時間分鐘（15–540，選用）",
  "Duration must be a positive whole number of seconds when Record Duration is checked.": "勾選錄製持續時間時，持續時間必須是正整數秒。",
  "Duration must be a positive whole number of seconds.": "持續時間必須是正整數秒。",
  "Edit": "編輯",
  "Edit cancelled.": "已取消編輯。",
  "Edit clip": "編輯片段",
  "Edit Group #{0}": "編輯群組 #{0}",
  "Edit group #{0}": "編輯群組 #{0}",
  "Edit Live Store": "編輯即時儲存區",
  "Edit source definition #{0}": "編輯來源定義 #{0}",
  "Edit Tape workflow #{0}": "編輯磁帶工作流程 #{0}",
  "Edit template": "編輯範本",
  "Edit workflow #{0}": "編輯工作流程 #{0}",
  "Editor": "編輯器",
  "EDL export failed — {0}": "EDL 匯出失敗 — {0}",
  "EDL exported: {0}": "EDL 已匯出：{0}",
  "EDL import failed — {0}": "EDL 匯入失敗 — {0}",
  "EDL imported: {0}": "EDL 已匯入：{0}",
  "Effective expiry": "有效到期",
  "Enable": "啟用",
  "Enable SSM": "啟用 SSM",
  "Enable timed recording with a start timecode": "以開始時間碼啟用計時錄製",
  "Encode": "編碼",
  "Encode:": "編碼：",
  "Enter": "Enter",
  "Enter a local Preview Media Input path first.": "請先輸入本機預覽媒體輸入路徑。",
  "Escape": "Escape",
  "Evaluation matches when now_secs reaches next_due_secs (shown in the config column / audit).": "當 now_secs 達到 next_due_secs 時評估為比對（顯示於設定欄／稽核）。",
  "Evaluation: {0} · action {1} · applied {2}{3}": "評估：{0} · 動作 {1} · 已套用 {2}{3}",
  "Evaluations": "評估次數",
  "Event id must be a non-negative integer.": "事件 ID 必須是非負整數。",
  "Event start (Unix epoch seconds)": "事件開始（Unix epoch 秒）",
  "Event start must be a non-negative integer (Unix epoch seconds).": "事件開始必須是非負整數（Unix epoch 秒）。",
  "Expect RTP framing on the UDP stream": "預期 UDP 串流使用 RTP 封裝",
  "ExpiredOnly": "ExpiredOnly",
  "Export groups failed — {0}": "匯出群組失敗 — {0}",
  "Exported": "已匯出",
  "Extra Servers": "額外伺服器",
  "Extra servers": "額外伺服器",
  "Extra servers saved for \"{0}\"": "已為 \"{0}\" 儲存額外伺服器",
  "Failed": "失敗",
  "Failed jobs for": "失敗作業：",
  "failed —": "失敗 —",
  "File": "檔案",
  "File Drive is required.": "檔案磁碟機為必填。",
  "Filename Pattern": "檔名模式",
  "Filename preview uses /api/filename/preview": "檔名預覽使用 /api/filename/preview",
  "Force 8-Bit Video": "強制 8 位元視訊",
  "Gang action": "聯動動作",
  "Gang All:": "全部聯動：",
  "Gang Recording": "聯動錄製",
  "Gang Recording (yellow = on)": "聯動錄製（黃色 = 開啟）",
  "Gang Recording is available for Manual, Recurring Segment and Web Service channels": "聯動錄製適用於手動、週期分段與 Web 服務頻道",
  "Gang unavailable": "聯動不可用",
  "Gops Per Segment": "每分段 GOP 數",
  "GPU detected": "偵測到 GPU",
  "GPU memory": "GPU 記憶體",
  "GPU utilization": "GPU 使用率",
  "Group name and address are required.": "群組名稱與位址為必填。",
  "Group Settings · Peer Address": "群組設定 · 對等位址",
  "Groups imported:": "已匯入群組：",
  "groups.json is invalid —": "groups.json 無效 —",
  "high threshold must be lower than the critical threshold.": "高閾值必須低於嚴重閾值。",
  "Highres Bitrate": "高解析位元率",
  "Home": "首頁",
  "Identity": "身分",
  "ignore discontinuity": "忽略不連續",
  "Immediate": "立即",
  "Import groups failed —": "匯入群組失敗 —",
  "Import groups failed — {0}": "匯入群組失敗 — {0}",
  "Import must be a groups array or an object with a groups array.": "匯入必須是群組陣列或包含群組陣列的物件。",
  "in Channel Display and Information": "於頻道顯示與資訊",
  "in stitch order (output starts": "依拼接順序（輸出開始於",
  "Inactive Specifications": "停用規格",
  "Inactive specifications": "停用規格",
  "Inactive specifications saved for \"{0}\"": "已為 \"{0}\" 儲存停用規格",
  "Index": "索引",
  "inherit global": "繼承全域",
  "Input Port": "輸入連接埠",
  "Insert": "插入",
  "Insert token:": "插入權杖：",
  "Invalid pattern:": "無效模式：",
  "is offline via": "離線，方式為",
  "is online via": "上線，方式為",
  "Is Output Stitched": "輸出已拼接",
  "Job expiry must be a whole number of hours (0 disables expiry).": "作業到期必須是整數小時（0 停用到期）。",
  "Job State": "作業狀態",
  "JPEG Quality (1–100)": "JPEG 品質（1–100）",
  "Label edits made while waiting apply at queue time; edits while recording/pending apply to the next job.": "等待期間的標籤編輯會於佇列時套用；錄製／待處理期間的編輯會套用於下一個作業。",
  "Last cleanup": "上次清理",
  "Last evaluation": "上次評估",
  "Leave empty for current time": "留空則使用目前時間",
  "Legacy configuration conversion failed — {0}": "舊版設定轉換失敗 — {0}",
  "Legacy configurations:": "舊版設定：",
  "Licensing": "授權",
  "Listener": "監聽端",
  "Listening...": "監聽中…",
  "Listed": "已列出",
  "Live Store \"{0}\" added · disk state {1} ({2}% used).": "即時儲存區 \"{0}\" 已新增 · 磁碟狀態 {1}（已使用 {2}%）。",
  "Live Store \"{0}\" deleted.": "即時儲存區 \"{0}\" 已刪除。",
  "Live Store \"{0}\" updated · disk state {1} ({2}% used).": "即時儲存區 \"{0}\" 已更新 · 磁碟狀態 {1}（已使用 {2}%）。",
  "Live Store name and location are required.": "即時儲存區名稱與位置為必填。",
  "Live Stream URL is required.": "即時串流 URL 為必填。",
  "Live Stream URL must be an HTTP or HTTPS address including the scheme.": "即時串流 URL 必須是包含配置的 HTTP 或 HTTPS 位址。",
  "Live Stream URL saved: {0}": "即時串流 URL 已儲存：{0}",
  "Local Users": "本機使用者",
  "Locked": "已鎖定",
  "Locked to live ingest worker": "鎖定至即時擷取工作程序",
  "Manage Users": "管理使用者",
  "Managed by": "管理者",
  "Manual action": "手動動作",
  "Master Mob ID": "主 Mob ID",
  "Match marker failed — {0}": "比對標記失敗 — {0}",
  "Matches": "比對次數",
  "Max Audio Streams": "最大音訊串流數",
  "Max Time-Shift (seconds)": "最大時移（秒）",
  "Memory": "記憶體",
  "milliseconds (1–60000)": "毫秒（1–60000）",
  "Mimir": "Mimir",
  "Mimir Configuration": "Mimir 設定",
  "Monitor": "監控者",
  "Move": "移動",
  "Move clip down": "將片段下移",
  "Move clip to trash": "將片段移至垃圾桶",
  "Move clip up": "將片段上移",
  "Move to trash": "移至垃圾桶",
  "moved to trash.": "已移至垃圾桶。",
  "Multi-tape capture recording \"{0}\"": "多磁帶擷取錄製 \"{0}\"",
  "Multicast Group IP Address": "多播群組 IP 位址",
  "must be a whole number between 1 and 65535.": "必須是 1 到 65535 的整數。",
  "must be between": "必須介於",
  "Mute Audio": "靜音",
  "NDI Access Discovery port 1–65535": "NDI Access Discovery 連接埠 1–65535",
  "NDI Discovery Port": "NDI 探索連接埠",
  "NDI source: stream identity from NDI Access Discovery (port 5960) and discovery port.": "NDI 來源：來自 NDI Access Discovery（連接埠 5960）的串流身分與探索連接埠。",
  "NDI stream name": "NDI 串流名稱",
  "network error:": "網路錯誤：",
  "new tape": "新磁帶",
  "next day / +24 h": "隔日／+24 小時",
  "next tape": "下一卷磁帶",
  "NMOS node port 1–65535": "NMOS 節點連接埠 1–65535",
  "No active resource warnings.": "沒有作用中的資源警告。",
  "No channel capture details": "沒有頻道擷取詳細資料",
  "No channel selected. Create a channel under Workflows & Jobs to see it here.": "未選取頻道。請在「工作流程與作業」下建立頻道以在此顯示。",
  "No channels available to record.": "沒有可錄製的頻道。",
  "No channels available — create a channel first": "沒有可用頻道 — 請先建立頻道",
  "No channels in group": "群組中沒有頻道",
  "No channels match the active Channel Group / Name Filter.": "沒有頻道符合作用中的頻道群組／名稱篩選。",
  "No channels yet.": "尚無頻道。",
  "No cleanup runs recorded yet.": "尚未記錄任何清理執行。",
  "No clips on this tape to order.": "此磁帶上沒有可排序的片段。",
  "No clips to capture on this tape.": "此磁帶上沒有可擷取的片段。",
  "No clips yet for this tape. Add one in the Clip panel.": "此磁帶尚無片段。請在片段面板新增。",
  "No Configure Source form exists for kind": "此類型沒有設定來源表單：",
  "No data": "沒有資料",
  "No defaults": "沒有預設值",
  "No evaluations recorded yet.": "尚未記錄任何評估。",
  "No extra settings": "沒有額外設定",
  "No jobs yet. Record a channel or run a workflow.": "尚無作業。請錄製頻道或執行工作流程。",
  "No live sources reported": "未回報即時來源",
  "No notifications reported": "未回報通知",
  "No recordings for this channel yet.": "此頻道尚無錄製。",
  "No resource metrics": "沒有資源度量",
  "No rule matched this marker.": "沒有規則符合此標記。",
  "No scalars reported": "未回報純量",
  "no source attached": "未附加來源",
  "No source types reported by the API.": "API 未回報來源類型。",
  "No SRT defaults reported": "未回報 SRT 預設值",
  "No status group entries": "沒有狀態群組項目",
  "no systems connected": "沒有連線的系統",
  "No systems yet. Create channels to register capture systems in this group.": "尚無系統。建立頻道以在此群組登錄擷取系統。",
  "No Tape jobs yet. Run a Tape workflow or use Whole Tape Capture / Capture Clips below.": "尚無磁帶作業。請執行磁帶工作流程或使用下方的整卷磁帶擷取／擷取片段。",
  "No tape selected.": "未選取磁帶。",
  "No Tape workflow yet. Create a Tape workflow above first.": "尚無磁帶工作流程。請先在上方建立磁帶工作流程。",
  "No Tape workflows yet. Create one above.": "尚無磁帶工作流程。請在上方建立。",
  "No test result yet.": "尚無測試結果。",
  "No users in this group.": "此群組沒有使用者。",
  "No workflow currently has legacy inline output_configurations. Create templates above and choose them in the Action Editor Outputs tab.": "目前沒有工作流程具有舊版內嵌 output_configurations。請在上方建立範本，並在動作編輯器的輸出分頁選取。",
  "No workflows yet. Create one above.": "尚無工作流程。請在上方建立。",
  "Node Port": "節點連接埠",
  "Not applicable in this build": "此版本不適用",
  "not available": "不可用",
  "Not configured": "未設定",
  "Not ready: channel is": "未就緒：頻道為",
  "Notification settings saved: {0}": "通知設定已儲存：{0}",
  "Now (Unix epoch seconds, optional)": "目前時間（Unix epoch 秒，選用）",
  "Now must be a non-negative integer (Unix epoch seconds).": "目前時間必須是非負整數（Unix epoch 秒）。",
  "Offline": "離線",
  "One pair is audible at a time": "一次僅一對可聽",
  "Open Source": "開源",
  "OpenCapture domain · Source": "OpenCapture 網域 · 來源",
  "Operator": "操作員",
  "Option name": "選項名稱",
  "Option value": "選項值",
  "Optional job base name": "選用作業基底名稱",
  "options failed —": "選項失敗 —",
  "Output": "輸出",
  "Output Kind": "輸出類型",
  "Output template #{0}": "輸出範本 #{0}",
  "output(s) linked": "個輸出已連結",
  "Outputs must be a JSON array.": "輸出必須是 JSON 陣列。",
  "Outputs must be a valid JSON array —": "輸出必須是有效的 JSON 陣列 —",
  "packets; flow control × 1472 must exceed buffer size": "封包；流量控制 × 1472 必須大於緩衝區大小",
  "Pair": "對",
  "Parse rules failed — {0}": "解析規則失敗 — {0}",
  "Parsed": "已解析",
  "Password (10–79 chars when set)": "密碼（設定時 10–79 字元）",
  "Paste a groups.json export first.": "請先貼上 groups.json 匯出內容。",
  "Paste EDL CSV rows first.": "請先貼上 EDL CSV 列。",
  "Pattern is empty.": "模式為空。",
  "Peer address": "對等位址",
  "Peer address is required.": "對等位址為必填。",
  "Peer address updated to \"{0}\"": "對等位址已更新為 \"{0}\"",
  "Pending": "待處理",
  "Pipeline stages": "管線階段",
  "Port must be a whole number between 1 and 65535.": "連接埠必須是 1 到 65535 的整數。",
  "Port Number": "連接埠號碼",
  "port {0} · manual {1}": "連接埠 {0} · 手動 {1}",
  "Preferences saved: start prompt": "偏好設定已儲存：開始提示",
  "Preview Banner": "預覽橫幅",
  "Preview cleanup selection (dry run) for": "預覽清理選取（試運行）：",
  "Preview filename": "預覽檔名",
  "Preview only (not locked)": "僅預覽（未鎖定）",
  "Preview port range start must not exceed the range end.": "預覽連接埠範圍起始不得超過範圍結束。",
  "Preview range end": "預覽範圍結束",
  "Preview range start": "預覽範圍起始",
  "Preview slate for": "預覽底板：",
  "Preview thumbnail for": "預覽縮圖：",
  "Preview:": "預覽：",
  "Primary": "主要",
  "Primary Configuration": "主要設定",
  "Primary File Path": "主要檔案路徑",
  "Primary Filename": "主要檔名",
  "Primary Folder Path": "主要資料夾路徑",
  "Probe Connection": "探測連線",
  "Probe connection failed — {0}": "探測連線失敗 — {0}",
  "Probe group peer reachability with a bounded TCP connect": "以有界 TCP 連線探測群組對等端可達性",
  "Probe poll interval must be 0 (disabled) or a whole number 5–3600 seconds.": "探測輪詢間隔必須為 0（停用）或 5–3600 的整數秒。",
  "Program:": "節目：",
  "Purge eligible terminal job records for \"{0}\" now? This records a cleanup run and cannot be undone.": "立即清除 \"{0}\" 符合條件的終止作業記錄？這會記錄一次清理執行且無法復原。",
  "Queued": "佇列中",
  "Queued / Failed Jobs": "佇列／失敗作業",
  "Queued jobs for": "佇列作業：",
  "Ready": "就緒",
  "Ready to record": "可錄製",
  "Receiver Timeout (seconds)": "接收端逾時（秒）",
  "Record All is disabled: Enable Immediate Ganged Start is off in Preferences.": "全部錄製已停用：偏好設定中的「啟用立即聯動開始」已關閉。",
  "Record All: no channels are ready to record (Waiting or Queued).": "全部錄製：沒有可錄製的頻道（Waiting 或 Queued）。",
  "Record every ganged channel": "錄製每個聯動頻道",
  "Record failed:": "錄製失敗：",
  "Record Ganged Custom: no channels are ready to record.": "自訂錄製聯動頻道：沒有可錄製的頻道。",
  "Record Ganged is disabled: Enable Immediate Ganged Start is off in Preferences.": "錄製聯動頻道已停用：偏好設定中的「啟用立即聯動開始」已關閉。",
  "Record Options": "錄製選項",
  "Record Options for channel #{0}": "頻道 #{0} 的錄製選項",
  "Record started:": "錄製已開始：",
  "recording channel": "正在錄製頻道",
  "Recording is not blocked.": "錄製未被封鎖。",
  "Recordings": "錄製",
  "Recordings for channel #{0}": "頻道 #{0} 的錄製",
  "Recording…": "錄製中…",
  "Recurring test input": "週期測試輸入",
  "Redundancy": "備援",
  "Reel1": "Reel1",
  "Register through NMOS IS-04/IS-05": "透過 NMOS IS-04/IS-05 登錄",
  "Registry API Version": "登錄 API 版本",
  "Rejected": "已拒絕",
  "Remove": "移除",
  "Remove field": "移除欄位",
  "Remove user": "移除使用者",
  "Remove user \"{0}\"": "移除使用者 \"{0}\"",
  "Remove user \"{0}\" from group \"{1}\"?": "從群組 \"{1}\" 移除使用者 \"{0}\"？",
  "Remove user failed — {0}": "移除使用者失敗 — {0}",
  "Remove user?": "移除使用者？",
  "Rename": "重新命名",
  "Rename tape": "重新命名磁帶",
  "Rename tape failed — {0}": "重新命名磁帶失敗 — {0}",
  "renamed to \"{0}\"": "已重新命名為 \"{0}\"",
  "Rendezvous": "會合模式",
  "Reported usage": "回報使用率",
  "Required duration in seconds": "所需持續時間（秒）",
  "Reset": "重設",
  "Resource warning:": "資源警告：",
  "Restore": "還原",
  "Restore clip": "還原片段",
  "Restore the tape from trash before capturing.": "擷取前請先從垃圾桶還原磁帶。",
  "restored.": "已還原。",
  "Resumed capture run #{0}": "已繼續擷取執行 #{0}",
  "Rewinds and records the whole tape through the selected Tape workflow.": "透過選取的磁帶工作流程倒帶並錄製整卷磁帶。",
  "Role": "角色",
  "Role for": "角色：",
  "RS422": "RS422",
  "RTMP Listener Port": "RTMP 監聽連接埠",
  "RTMP listener port 1–65535": "RTMP 監聽連接埠 1–65535",
  "RTMP listener source: stream name and listener port (documented default 1935).": "RTMP 監聽來源：串流名稱與監聽連接埠（文件預設 1935）。",
  "RTMP stream name (default myStream)": "RTMP 串流名稱（預設 myStream）",
  "Run manual cleanup for": "執行手動清理：",
  "Run workflow #{0}": "執行工作流程 #{0}",
  "S3Deploy": "S3Deploy",
  "S3Push": "S3Push",
  "Save action failed — {0}": "儲存動作失敗 — {0}",
  "Save changes": "儲存變更",
  "Save clip": "儲存片段",
  "Save clip order failed — {0}": "儲存片段順序失敗 — {0}",
  "Save Extra Servers": "儲存額外伺服器",
  "Save extra servers failed — {0}": "儲存額外伺服器失敗 — {0}",
  "Save group": "儲存群組",
  "Save Inactive Specifications": "儲存停用規格",
  "Save inactive specifications failed — {0}": "儲存停用規格失敗 — {0}",
  "Save Live Store failed — {0}": "儲存即時儲存區失敗 — {0}",
  "Save role": "儲存角色",
  "Save role for": "儲存角色：",
  "Save settings failed — {0}": "儲存設定失敗 — {0}",
  "Save Store": "儲存儲存區",
  "Save Template": "儲存範本",
  "Save trigger": "儲存觸發器",
  "Save trigger failed — {0}": "儲存觸發器失敗 — {0}",
  "saved.": "已儲存。",
  "Scheduler": "排程器",
  "SDI input configuration from the Source model (input port, 8-bit conversion, time-shift).": "來自來源模型的 SDI 輸入設定（輸入連接埠、8 位元轉換、時移）。",
  "SDI input port (1–64)": "SDI 輸入連接埠（1–64）",
  "Secondary": "次要",
  "Secondary Configuration": "次要設定",
  "Secondary File Path": "次要檔案路徑",
  "Secondary Filename": "次要檔名",
  "Secondary Folder Path": "次要資料夾路徑",
  "seconds; 0–10": "秒；0–10",
  "Segment Duration (seconds)": "分段持續時間（秒）",
  "Segment minutes must be a whole number between 5 and 480.": "分段分鐘數必須是 5 到 480 的整數。",
  "Segmentation type id must be an integer 0–65535.": "分段類型 ID 必須是 0–65535 的整數。",
  "Select a channel for the trigger.": "請為觸發器選取頻道。",
  "Select a tape before setting the clip order.": "設定片段順序前請先選取磁帶。",
  "Select a tape first.": "請先選取磁帶。",
  "Select a Tape workflow.": "請選取磁帶工作流程。",
  "Select a workflow to inspect its legacy inline output_configurations list.": "選取工作流程以檢視其舊版內嵌 output_configurations 清單。",
  "Select a workflow with legacy output_configurations first.": "請先選取具有舊版 output_configurations 的工作流程。",
  "Select at least one action.": "請至少選取一個動作。",
  "Select at least one channel to record.": "請至少選取一個要錄製的頻道。",
  "Select tape": "選取磁帶",
  "select this card to show it in Channel Display and Information": "選取此卡片以在頻道顯示與資訊中顯示",
  "Selected": "已選取",
  "selected.": "已選取。",
  "Server": "伺服器",
  "Set clip order failed — {0}": "設定片段順序失敗 — {0}",
  "Settings saved: thresholds": "設定已儲存：閾值",
  "Show": "顯示",
  "Show Group Details for #{0}": "顯示群組 #{0} 的詳細資料",
  "Show status and cleanup history for": "顯示狀態與清理歷程：",
  "shown in Channel Display and Information": "顯示於頻道顯示與資訊",
  "skipped (trigger not gang-eligible).": "已略過（觸發器不符合聯動資格）。",
  "Source definition #{0}": "來源定義 #{0}",
  "Source Display ·": "來源顯示 ·",
  "Source Display · no channel available": "來源顯示 · 無可用頻道",
  "source failed —": "來源失敗 —",
  "Source File Selections": "來源檔案選取",
  "Source is required.": "來源為必填。",
  "Source Lock": "來源鎖定",
  "Source Lock: locked": "來源鎖定：已鎖定",
  "Source Mob ID": "來源 Mob ID",
  "Source Name": "來源名稱",
  "Source name is required for": "需要來源名稱：",
  "Source Specific Multicast (IGMPv3)": "來源特定多播（IGMPv3）",
  "SRT Buffer Size (bytes)": "SRT 緩衝區大小（位元組）",
  "SRT Flow Control (packets)": "SRT 流量控制（封包）",
  "SRT Latency (ms)": "SRT 延遲（毫秒）",
  "SRT Output Mode (File-Based Location Required)": "SRT 輸出模式（需要檔案型位置）",
  "SRT receiver defaults are the normative OpenCapture values (buffer 120000000 B, latency 120 ms, flow control 81920 packets). Flow control × 1472 must exceed the buffer size.": "SRT 接收端預設值為規範的 OpenCapture 值（緩衝區 120000000 B、延遲 120 ms、流量控制 81920 封包）。流量控制 × 1472 必須大於緩衝區大小。",
  "ST 2110 + NMOS source: NMOS registration flag, registry API version 1.3, node port 4212, connection port 3215 and up to 4 audio streams.": "ST 2110 + NMOS 來源：NMOS 登錄旗標、登錄 API 版本 1.3、節點連接埠 4212、連線連接埠 3215，以及最多 4 個音訊串流。",
  "ST 2110 Primary": "ST 2110 主要",
  "ST 2110 primary/secondary status": "ST 2110 主要／次要狀態",
  "Standalone": "獨立",
  "start (record)": "開始（錄製）",
  "Start (Timecode) is required for Timed Recording (HH:MM:SS:FF).": "計時錄製需要開始（時間碼）（HH:MM:SS:FF）。",
  "Start (Timecode) must use HH:MM:SS:FF.": "開始（時間碼）必須使用 HH:MM:SS:FF。",
  "Start ganged recording?": "開始聯動錄製？",
  "Start recording on": "開始錄製於",
  "Start recording on every ganged channel that is ready?": "在每個就緒的聯動頻道上開始錄製？",
  "Start recording on this channel. Ganged channel checkboxes list the selected channel(s).": "在此頻道開始錄製。聯動頻道核取方塊會列出選取的頻道。",
  "Start Timecode": "開始時間碼",
  "started → channel #{0}": "已開始 → 頻道 #{0}",
  "State-derived levels (no readable media file)": "狀態衍生等級（無可讀取的媒體檔案）",
  "StitchedClip": "StitchedClip",
  "Stop (Timecode) must use HH:MM:SS:FF.": "停止（時間碼）必須使用 HH:MM:SS:FF。",
  "Stop all": "全部停止",
  "Stop All is disabled: Enable Immediate Ganged Stop is off in Preferences.": "全部停止已停用：偏好設定中的「啟用立即聯動停止」已關閉。",
  "Stop All: no channels are currently recording.": "全部停止：目前沒有頻道正在錄製。",
  "Stop every ganged channel": "停止每個聯動頻道",
  "Stop every ganged channel that is currently recording?": "停止每個目前正在錄製的聯動頻道？",
  "Stop Ganged is disabled: Enable Immediate Ganged Stop is off in Preferences.": "停止聯動頻道已停用：偏好設定中的「啟用立即聯動停止」已關閉。",
  "Stop ganged recording?": "停止聯動錄製？",
  "Stop recording on channel #{0}": "停止頻道 #{0} 的錄製",
  "Store status & cleanup — {0}": "儲存區狀態與清理 — {0}",
  "Stream": "串流",
  "Stream identity from Access Discovery": "來自 Access Discovery 的串流身分",
  "Stream Name": "串流名稱",
  "System resource notifications are disabled.": "系統資源通知已停用。",
  "Systems": "系統",
  "Tape #{0}": "磁帶 #{0}",
  "Tape is in the trash": "磁帶在垃圾桶中",
  "Tape Name": "磁帶名稱",
  "Tape name is required.": "磁帶名稱為必填。",
  "Tape preview source": "磁帶預覽來源",
  "Tape Primary Output": "磁帶主要輸出",
  "Tape Secondary Output": "磁帶次要輸出",
  "Tape trash update failed — {0}": "更新磁帶垃圾桶失敗 — {0}",
  "Tape workflow": "磁帶工作流程",
  "Tape workflow #{0}": "磁帶工作流程 #{0}",
  "Tape workflow failed — {0}": "磁帶工作流程失敗 — {0}",
  "Tape workflow name and source are required.": "磁帶工作流程名稱與來源為必填。",
  "Tape:": "磁帶：",
  "Template edit cancelled.": "已取消範本編輯。",
  "template(s) created,": "個範本已建立，",
  "Terminal jobs / expired": "終止作業數／已到期數",
  "Tertiary": "第三",
  "Test": "測試",
  "Test trigger — {0}": "測試觸發器 — {0}",
  "These fields must be whole numbers: {0}": "這些欄位必須是整數：{0}",
  "thresholds must be between 1 and": "閾值必須介於 1 與",
  "thresholds must be numbers.": "閾值必須是數字。",
  "Timecode": "時間碼",
  "Timecode Source for": "時間碼來源：",
  "Timecode Source:": "時間碼來源：",
  "Timecode ·": "時間碼 ·",
  "Timed": "計時",
  "Timestamp must be a non-negative integer.": "時間戳必須是非負整數。",
  "to complete the run.": "以完成執行。",
  "to groups.json.": "至 groups.json。",
  "to wait for \"{0}\"": "以等待 \"{0}\"",
  "Toggle audio output for this channel": "切換此頻道的音訊輸出",
  "Transport Stream over UDP/RTP input: multicast group, port, SSM, RTP framing and time-shift.": "UDP/RTP 上的 Transport Stream 輸入：多播群組、連接埠、SSM、RTP 封裝與時移。",
  "Trap preview failed — {0}": "陷阱預覽失敗 — {0}",
  "Trap preview ready: {0}.": "陷阱預覽就緒：{0}。",
  "Trash": "垃圾桶",
  "Trash clip failed — {0}": "移至垃圾桶失敗 — {0}",
  "Trashed": "已移至垃圾桶",
  "Trigger \"{0}\" created ({1} · #{2}).": "觸發器 \"{0}\" 已建立（{1} · #{2}）。",
  "Trigger \"{0}\" deleted.": "觸發器 \"{0}\" 已刪除。",
  "Trigger \"{0}\" disabled.": "觸發器 \"{0}\" 已停用。",
  "Trigger \"{0}\" enabled.": "觸發器 \"{0}\" 已啟用。",
  "Trigger \"{0}\" updated ({1} · {2}).": "觸發器 \"{0}\" 已更新（{1} · {2}）。",
  "Trigger metrics & audit — {0}": "觸發器度量與稽核 — {0}",
  "Trigger name is required.": "觸發器名稱為必填。",
  "Trigger test failed — {0}": "觸發器測試失敗 — {0}",
  "Trigger Type": "觸發器類型",
  "Trigger update failed — {0}": "觸發器更新失敗 — {0}",
  "TS over RTP": "RTP 上的 TS",
  "UDP multicast group address": "UDP 多播群組位址",
  "UDP port 1–65535": "UDP 連接埠 1–65535",
  "Unavailable": "不可用",
  "Ungang All:": "全部取消聯動：",
  "Unique source name; prohibited characters are rejected.": "唯一來源名稱；禁止字元會被拒絕。",
  "Unknown": "未知",
  "Unmute Audio": "取消靜音",
  "Update": "更新",
  "Update Clip": "更新片段",
  "Update clip": "更新片段",
  "Update Peer Address": "更新對等位址",
  "Update peer address failed —": "更新對等位址失敗 —",
  "Update source #{0}": "更新來源 #{0}",
  "Update user failed — {0}": "更新使用者失敗 — {0}",
  "updated).": "已更新）。",
  "User": "使用者",
  "User \"{0}\"": "使用者 \"{0}\"",
  "User Name": "使用者名稱",
  "User name is required.": "使用者名稱為必填。",
  "Uses trigger config when empty": "留空時使用觸發器設定",
  "Value": "值",
  "Variable": "變數",
  "Variable values are stored with the channel options (for example source_file selections).": "變數值會與頻道選項一併儲存（例如 source_file 選取）。",
  "Variables": "變數",
  "Video Details": "視訊詳細資料",
  "VTR fast forward": "VTR 快轉",
  "VTR playing": "VTR 播放中",
  "VTR stopped": "VTR 已停止",
  "Waiting": "等待中",
  "Waiting for Tape": "等待磁帶",
  "Waiting for Tape: insert \"{0}\"": "等待磁帶：插入 \"{0}\"",
  "WaitingForTape": "等待磁帶",
  "Warning and critical thresholds must be whole numbers between 1 and 100.": "警告與嚴重閾值必須是 1 到 100 的整數。",
  "Warning threshold must be lower than the critical threshold.": "警告閾值必須低於嚴重閾值。",
  "Webproxy Bitrate": "代理位元率",
  "Webproxy Height": "代理高度",
  "Webproxy Width": "代理寬度",
  "White": "白色",
  "with actions [\"Tape\"].": "包含 actions [\"Tape\"]。",
  "Workflow #{0}": "工作流程 #{0}",
  "Workflow JSON is invalid —": "工作流程 JSON 無效 —",
  "Workflow name and source are required.": "工作流程名稱與來源為必填。",
  "Workflow Name is required.": "工作流程名稱為必填。",
  "{0} applied": "{0} 個已套用",
  "{0} enabled": "{0} 個已啟用",
  "{0} eval · {1} match · {2} applied · {3} rejected": "{0} 次評估 · {1} 次比對 · {2} 次套用 · {3} 次拒絕",
  "{0} evaluations": "{0} 次評估",
  "{0} hours": "{0} 小時",
  "{0} matches": "{0} 次比對",
  "{0} min": "{0} 分鐘",
  "{0} min · auto start {1} · next due {2}": "{0} 分鐘 · 自動開始 {1} · 下次到期 {2}",
  "{0} rejected": "{0} 次拒絕",
  "{0} rule(s)": "{0} 個規則",
  "{0} runs · {1} purged": "{0} 次執行 · 已清除 {1} 個",
  "{0} terminal · {1} expired": "{0} 個終止 · {1} 個到期",
  "{0} triggers": "{0} 個觸發器",
  "{0} active session(s)": "{0} 個作用中工作階段",
  "{0} candidate(s)": "{0} 個候選",
  "{0} channels": "{0} 個頻道",
  "{0} clips": "{0} 個片段",
  "{0} jobs": "{0} 個作業",
  "{0} kinds": "{0} 種",
  "{0} rows": "{0} 列",
  "{0} saved": "已儲存 {0} 個",
  "{0} shown": "顯示 {0} 個",
  "{0} stores": "{0} 個儲存區",
  "{0} tapes": "{0} 卷磁帶",
  "{0} templates": "{0} 個範本",
  "{0} workflows": "{0} 個工作流程",
  "{0} groups": "{0} 個群組",
  "{0} OIDs": "{0} 個 OID",
  "{0} trigger": "{0} 個觸發器",
  "{0} store": "{0} 個儲存區",
  "created": "已建立",
  "updated": "已更新",
  "added": "已新增",
  "Ok": "正常",
  "Warning": "警告",
  "Critical": "嚴重",
  "ok": "ok",
  "Channel #{0} options failed — {1}": "頻道 #{0} 選項失敗 — {1}",
  "Gang action {0} failed — {1}": "聯動動作 {0} 失敗 — {1}",
  "Gang All: {0} channel(s) ganged{1}": "全部聯動：{0} 個頻道已聯動{1}",
  "Ungang All: {0} channel(s) unganged.{1}": "全部取消聯動：{0} 個頻道已取消聯動。{1}",
  "Record All: {0}{1}": "全部錄製：{0}{1}",
  "Record Ganged: {0}{1}": "錄製聯動頻道：{0}{1}",
  "Stop All: {0}{1}": "全部停止：{0}{1}",
  "Stop Ganged: {0}{1}": "停止聯動頻道：{0}{1}",
  "Channel #{0} {1} saved.": "頻道 #{0} {1} 已儲存。",
  "Save {0} failed — {1}": "儲存 {0} 失敗 — {1}",
  "Channel #{0}: {1} → {2}": "頻道 #{0}：{1} → {2}",
  "Channel #{0}: {1} failed — {2}": "頻道 #{0}：{1} 失敗 — {2}",
  "Record started: {0}": "錄製已開始：{0}",
  "Record failed: {0}": "錄製失敗：{0}",
  "Channel #{0} \"{1}\" created ({2}).": "頻道 #{0} \"{1}\" 已建立（{2}）。",
  "Workflow #{0} started → channel #{1}{2}": "工作流程 #{0} 已開始 → 頻道 #{1}{2}",
  "Workflow #{0} deleted.": "工作流程 #{0} 已刪除。",
  "Workflow #{0}: {1} failed — {2}": "工作流程 #{0}：{1} 失敗 — {2}",
  "Output template #{0} \"{1}\" {2}.": "輸出範本 #{0} \"{1}\" {2}。",
  "{0} output template failed — {1}": "{0}輸出範本失敗 — {1}",
  "Converted workflow #{0}: {1} template(s) created, {2}": "已轉換工作流程 #{0}：已建立 {1} 個範本，{2}",
  "Output template #{0} \"{1}\" deleted.": "輸出範本 #{0} \"{1}\" 已刪除。",
  "Workflow #{0} \"{1}\" saved ({2} action · {3} outputs).": "工作流程 #{0} \"{1}\" 已儲存（{2} 動作 · {3} 個輸出）。",
  "Burn-in rendered to {0}": "燒錄已產生至 {0}",
  "Workflow JSON is invalid — {0}": "工作流程 JSON 無效 — {0}",
  "Outputs must be a valid JSON array — {0}": "輸出必須是有效的 JSON 陣列 — {0}",
  "Workflow #{0} \"{1}\" created.": "工作流程 #{0} \"{1}\" 已建立。",
  "No Configure Source form exists for kind {0}.": "類型 {0} 沒有設定來源表單。",
  "Editing \"{0}\" (#{1}, {2}). Change fields and press Update source #{3}.": "正在編輯 \"{0}\"（#{1}，{2}）。變更欄位並按更新來源 #{3}。",
  "Source name is required for {0}.": "{0} 需要來源名稱。",
  "These fields must be whole numbers: {0}.": "這些欄位必須是整數：{0}。",
  "SRT flow control × 1472 must exceed the buffer size (flow control × 1472 = {0} ≤ {1}).": "SRT 流量控制 × 1472 必須大於緩衝區大小（流量控制 × 1472 = {0} ≤ {1}）。",
  "Source definition #{0} \"{1}\" ({2}) {3}.": "來源定義 #{0} \"{1}\"（{2}）{3}。",
  "{0} source failed — {1}": "{0}來源失敗 — {1}",
  "Source definition #{0} \"{1}\" deleted.": "來源定義 #{0} \"{1}\" 已刪除。",
  "Editing Tape workflow #{0} \"{1}\".": "正在編輯磁帶工作流程 #{0} \"{1}\"。",
  "Whole Tape Capture: job #{0}{1}": "整卷磁帶擷取：作業 #{0}{1}",
  "Capture Clips: job #{0}{1}": "擷取片段：作業 #{0}{1}",
  "Whole Tape Capture failed — {0}": "整卷磁帶擷取失敗 — {0}",
  "Capture Clips failed — {0}": "擷取片段失敗 — {0}",
  "EDL exported: {0} ({1})": "EDL 已匯出：{0}（{1}）",
  "Tape workflow #{0} \"{1}\" {2} with actions [\"Tape\"].": "磁帶工作流程 #{0} \"{1}\" {2}，包含 actions [\"Tape\"]。",
  "{0} Tape workflow failed — {1}": "{0}磁帶工作流程失敗 — {1}",
  "Tape workflow #{0} started → channel #{1}{2}": "磁帶工作流程 #{0} 已開始 → 頻道 #{1}{2}",
  "Tape workflow #{0} deleted.": "磁帶工作流程 #{0} 已刪除。",
  "Tape workflow #{0}: {1} failed — {2}": "磁帶工作流程 #{0}：{1} 失敗 — {2}",
  "Tape #{0} \"{1}\" created.": "磁帶 #{0} \"{1}\" 已建立。",
  "Tape #{0} renamed to \"{1}\".": "磁帶 #{0} 已重新命名為 \"{1}\"。",
  "Tape \"{0}\" {1}": "磁帶 \"{0}\" {1}",
  "Tape \"{0}\" deleted ({1} removed).": "磁帶 \"{0}\" 已刪除（移除 {1}）。",
  "Clip #{0} \"{1}\" saved{2}": "片段 #{0} \"{1}\" 已儲存{2}",
  "Clip #{0} \"{1}\" updated{2}": "片段 #{0} \"{1}\" 已更新{2}",
  "{0} failed — {1}": "{0}失敗 — {1}",
  "Clip \"{0}\" {1}": "片段 \"{0}\" {1}",
  "Clip \"{0}\" deleted.": "片段 \"{0}\" 已刪除。",
  "Clip stitch order saved · timecode override {0}.": "片段拼接順序已儲存 · 時間碼覆寫 {0}。",
  "Resumed capture run #{0} on tape \"{1}\" (resume #{2}).": "已繼續擷取執行 #{0}，磁帶 \"{1}\"（繼續 #{2}）。",
  "Capture run #{0} cancelled.": "擷取執行 #{0} 已取消。",
  "Capture run #{0} waiting for tape: {1}.": "擷取執行 #{0} 正在等待磁帶：{1}。",
  "Capture run #{0} completed.": "擷取執行 #{0} 已完成。",
  "Capture run {0} failed — {1}": "擷取執行 {0} 失敗 — {1}",
  "Editing group #{0} \"{1}\".": "正在編輯群組 #{0} \"{1}\"。",
  "Group #{0} \"{1}\" ({2}, {3}) {4}.": "群組 #{0} \"{1}\"（{2}，{3}）{4}。",
  "Group #{0} \"{1}\" deleted.": "群組 #{0} \"{1}\" 已刪除。",
  "{0} group failed — {1}": "{0}群組失敗 — {1}",
  "User \"{0}\" role set to {1}.": "使用者 \"{0}\" 角色已設為 {1}。",
  "User \"{0}\" removed from \"{1}\".": "使用者 \"{0}\" 已從 \"{1}\" 移除。",
  "User \"{0}\" ({1}) added to \"{2}\".": "使用者 \"{0}\"（{1}）已新增至 \"{2}\"。",
  "Exported {0} to groups.json.": "已匯出 {0} 至 groups.json。",
  "Groups imported: {0} ({1} added, {2} updated).": "已匯入群組：{0}（新增 {1}，更新 {2}）。",
  "Parsed {0} DAI rule(s).": "已解析 {0} 個 DAI 規則。",
  "{0} channel": "{0} 個頻道",
  "{0} clip": "{0} 個片段",
  "{0} job": "{0} 個作業",
  "{0} group": "{0} 個群組",
  "{0} user": "{0} 個使用者",
  "{0} workflow": "{0} 個工作流程",
  "{0} tape": "{0} 卷磁帶",
  "{0} template": "{0} 個範本",
  "{0} kind": "{0} 種",
  "{0} row": "{0} 列",
  "{0} OID": "{0} 個 OID",
  "{0} saved.": "已儲存 {0} 個。",
  "No recordings yet.": "尚無錄製。",
  "No recordings": "尚無錄製",
  "No output templates": "尚無輸出範本",
  "No workflows": "尚無工作流程",
  "No jobs": "尚無作業",
  "No tapes": "尚無磁帶",
  "No clips": "尚無片段",
  "No groups": "尚無群組",
  "No channels": "尚無頻道",
  "No triggers": "尚無觸發器",
  "No stores": "尚無儲存區",
  "inherit": "繼承",
  "off": "關閉",
  "on": "開啟",
  "yes": "是",
  "no": "否",
  "stop": "停止",
  "—": "—",
  "effective {0}": "有效 {0}",
  "Eligible now (expired / pressure)": "目前符合條件（到期／壓力）",
  "Add Live Store failed — {0}": "新增即時儲存區失敗 — {0}",
  "expiry {0} · {1} · batch {2} · auto {3}": "到期 {0} · {1} · 批次 {2} · 自動 {3}",
  "{0} queued": "{0} 個佇列",
  "{0} failed": "{0} 個失敗",
  "{0} defaults": "{0} 個預設值",
  "{0} fps": "{0} fps",
  "{0}-bit": "{0} 位元",
  "{0} active": "{0} 個作用中",
  "{0} current": "{0} 個目前",
  "queued": "佇列",
  "generated": "產生",
  "Audio source: generated": "音訊來源：產生",
  "Audio source: media": "音訊來源：媒體",
  "Timecode {0} ({1})": "時間碼 {0}（{1}）",
  "captions {0}": "字幕 {0}",
  "Master Mob ID {0}": "主 Mob ID {0}",
  "Source Mob ID {0}": "來源 Mob ID {0}",
  "Create {0} source": "建立 {0} 來源",
  "Configure Source - {0}": "設定來源 - {0}"
  };
  const EN = {};
  for (const key of Object.keys(ZH_HANT)) EN[key] = key;
  const DICTIONARY = { en: EN, 'zh-Hant': ZH_HANT };

  function normalizeLanguage(value) {
    const raw = String(value == null ? '' : value).trim();
    if (!raw) return 'en';
    const lower = raw.toLowerCase();
    if (lower === 'en' || lower === 'en-us' || lower === 'en-gb') return 'en';
    if (lower === 'zh-hant' || lower === 'zh-tw' || lower === 'zh_tw' || lower === 'zh-hk' || lower === 'zh_hk' || lower.startsWith('zh')) {
      return 'zh-Hant';
    }
    return 'en';
  }

  function escapeRegex(s) {
    return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  }

  // Compile template patterns (keys containing {0}, {1}, ...) for the non-English languages.
  const compiled = {};
  for (const lang of SUPPORTED) {
    if (lang === 'en') continue;
    const exact = new Map();
    const patterns = [];
    const dict = DICTIONARY[lang] || {};
    for (const key of Object.keys(dict)) {
      const value = dict[key];
      if (typeof value !== 'string' || !value) continue;
      if (/\{\d+\}/.test(key)) {
        const parts = key.split(/\{\d+\}/);
        const literal = parts.join('');
        // Count-like patterns ("{0} channels", "{0} hours", "{0} runs · {1} purged") only
        // accept a numeric leading value when the key has no other placeholders, so generic
        // English sentences ending in the same word are never mangled.
        const countPattern = /^\{0\} [^{}]*$/.test(key);
        const source = countPattern
          ? '^([0-9]+)' + escapeRegex(parts[1]) + '$'
          : '^' + parts.map(escapeRegex).join('([\\s\\S]+?)') + '$';
        patterns.push({ key, regex: new RegExp(source), translation: value, literal });
      } else {
        exact.set(key, value);
      }
    }
    patterns.sort((a, b) => b.literal.length - a.literal.length || b.key.length - a.key.length);
    compiled[lang] = { exact, patterns };
  }

  let currentLanguage = 'en';
  let docRef = null;
  let observer = null;
  const trackedText = new Set();
  const trackedElements = new Set();
  const textOrig = new WeakMap();
  const textRendered = new WeakMap();
  const attrState = new WeakMap();
  const ATTRS = ['title', 'aria-label', 'placeholder', 'alt'];

  function interpolate(template, vars) {
    if (vars === undefined || vars === null) return template;
    const list = Array.isArray(vars) ? vars : [vars];
    return template.replace(/\{(\d+)\}/g, (m, n) => {
      const i = Number(n);
      if (i < list.length && list[i] !== undefined && list[i] !== null) return String(list[i]);
      return m;
    });
  }

  function rawTranslate(source, lang) {
    const text = String(source == null ? '' : source);
    if (!text) return text;
    if (lang === 'en') return text;
    const table = compiled[lang];
    if (!table) return text;
    if (table.exact.has(text)) return table.exact.get(text);
    for (const entry of table.patterns) {
      const m = entry.regex.exec(text);
      if (m) {
        // Patterns may repeat a placeholder index or use fewer groups than placeholders;
        // captured fragments that are themselves exact labels are localized.
        let out = '';
        let last = 0;
        const re = /\{(\d+)\}/g;
        let mm;
        let group = 1;
        while ((mm = re.exec(entry.translation))) {
          out += entry.translation.slice(last, mm.index);
          const captured = m[group];
          group += 1;
          if (captured === undefined) {
            out += mm[0];
          } else {
            const label = table.exact.get(captured);
            out += label !== undefined ? label : captured;
          }
          last = re.lastIndex;
        }
        out += entry.translation.slice(last);
        return out;
      }
    }
    return text;
  }

  function translateCore(core, lang) {
    const out = rawTranslate(core, lang);
    if (out !== core) return out;
    // "Label:" reuses the exact "Label" entry and switches to a full-width colon.
    if (/:\s*$/.test(core)) {
      const trimmed = core.replace(/:\s*$/, '');
      if (trimmed) {
        const b = rawTranslate(trimmed, lang);
        if (b !== trimmed) return b + '：';
      }
    }
    // Composite status lines separated by the middle-dot separator translate per segment.
    if (core.includes(' · ')) {
      const parts = core.split(' · ');
      let changed = false;
      const translated = parts.map((part) => {
        const t = translateCore(part, lang);
        if (t !== part) changed = true;
        return t;
      });
      if (changed) return translated.join(' · ');
    }
    return core;
  }

  /** Translate a dictionary key (exact entry, optionally with {0} placeholders) or a
   * runtime English string (exact or template pattern). Unknown strings fall back to the
   * English source so server-origin messages never break. */
  function t(source, vars, lang) {
    const target = normalizeLanguage(lang || currentLanguage);
    const text = String(source == null ? '' : source);
    if (target === 'en') return interpolate(text, vars);
    const dict = DICTIONARY[target] || {};
    let out;
    if (Object.prototype.hasOwnProperty.call(dict, text)) {
      out = dict[text];
    } else {
      out = translateCore(text, target);
    }
    return interpolate(out, vars);
  }

  function translate(source, lang) {
    return t(source, undefined, lang);
  }

  function lookup(source, lang) {
    const target = normalizeLanguage(lang || currentLanguage);
    const input = String(source == null ? '' : source);
    if (target === 'en') return input;
    const out = translateCore(input, target);
    return out === input ? null : out;
  }

  function translateWithWhitespace(source, lang) {
    const m = /^(\s*)([\s\S]*?)(\s*)$/.exec(String(source == null ? '' : source));
    if (!m || !m[2]) return source;
    const core = m[2];
    const translated = translateCore(core, lang);
    return translated === core ? source : m[1] + translated + m[3];
  }

  function skipped(node) {
    if (!node) return true;
    const el = node.nodeType === 1 ? node : node.parentElement;
    if (!el || typeof el.closest !== 'function') return false;
    if (el.closest('[data-i18n-skip]')) return true;
    if (el.closest('script,style,noscript,textarea,code,pre,svg')) return true;
    return false;
  }

  function processTextNode(node) {
    if (!node || node.nodeType !== 3) return;
    if (skipped(node)) return;
    const current = node.nodeValue;
    if (current == null || !current.trim()) return;
    const last = textRendered.get(node);
    if (current !== last) {
      // Application wrote new content (or first time seen): treat as source.
      textOrig.set(node, current);
    }
    let original = textOrig.get(node);
    if (original === undefined) {
      original = current;
      textOrig.set(node, original);
    }
    const translated = translateWithWhitespace(original, currentLanguage);
    textRendered.set(node, translated);
    trackedText.add(node);
    if (current !== translated) node.nodeValue = translated;
  }

  function processAttr(el, attr) {
    if (!el || el.nodeType !== 1 || !el.hasAttribute(attr)) return;
    if (skipped(el)) return;
    const current = el.getAttribute(attr);
    if (current == null || !current.trim()) return;
    let map = attrState.get(el);
    if (!map) {
      map = new Map();
      attrState.set(el, map);
    }
    let rec = map.get(attr);
    if (!rec || current !== rec.last) {
      rec = { orig: current, last: current };
      map.set(attr, rec);
    }
    const translated = translateWithWhitespace(rec.orig, currentLanguage);
    rec.last = translated;
    trackedElements.add(el);
    if (current !== translated) el.setAttribute(attr, translated);
  }

  function walkElement(el) {
    if (!el || el.nodeType !== 1) return;
    const tag = el.tagName ? el.tagName.toUpperCase() : '';
    if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'NOSCRIPT' || tag === 'TEXTAREA' || tag === 'CODE' || tag === 'PRE' || tag === 'SVG') return;
    if (el.hasAttribute && el.hasAttribute('data-i18n-skip')) return;
    for (const attr of ATTRS) processAttr(el, attr);
    const child = el.firstChild;
    if (!child) return;
    if (child.nodeType === 3) processTextNode(child);
    else if (child.nodeType === 1) walkElement(child);
    let next = child.nextSibling;
    while (next) {
      if (next.nodeType === 3) processTextNode(next);
      else if (next.nodeType === 1) walkElement(next);
      next = next.nextSibling;
    }
  }

  function scan(root) {
    const start = root && root.nodeType ? root : (docRef && docRef.documentElement);
    if (!start) return;
    if (start.nodeType === 3) {
      processTextNode(start);
    } else if (start.nodeType === 1) {
      if (start.tagName === 'HTML') {
        for (const attr of ATTRS) processAttr(start, attr);
        let child = start.firstChild;
        while (child) {
          if (child.nodeType === 1) walkElement(child);
          else if (child.nodeType === 3) processTextNode(child);
          child = child.nextSibling;
        }
      } else {
        walkElement(start);
      }
    }
  }

  function retranslateTracked() {
    for (const node of Array.from(trackedText)) {
      if (!node.isConnected) {
        trackedText.delete(node);
        continue;
      }
      const original = textOrig.get(node);
      if (original === undefined) continue;
      if (skipped(node)) continue;
      const translated = translateWithWhitespace(original, currentLanguage);
      textRendered.set(node, translated);
      if (node.nodeValue !== translated) node.nodeValue = translated;
    }
    for (const el of Array.from(trackedElements)) {
      if (!el.isConnected) {
        trackedElements.delete(el);
        continue;
      }
      const map = attrState.get(el);
      if (!map) continue;
      for (const [attr, rec] of map.entries()) {
        if (!el.hasAttribute(attr)) continue;
        if (skipped(el)) continue;
        const translated = translateWithWhitespace(rec.orig, currentLanguage);
        rec.last = translated;
        if (el.getAttribute(attr) !== translated) el.setAttribute(attr, translated);
      }
    }
  }

  function handleMutations(mutations) {
    for (const m of mutations) {
      if (m.type === 'characterData') {
        processTextNode(m.target);
      } else if (m.type === 'attributes') {
        processAttr(m.target, m.attributeName);
      } else if (m.type === 'childList') {
        for (const node of m.addedNodes) {
          if (node.nodeType === 3) processTextNode(node);
          else if (node.nodeType === 1) walkElement(node);
        }
      }
    }
  }

  function persistLanguage(lang) {
    try {
      if (!global || !global.localStorage) return;
      global.localStorage.setItem(STORAGE_KEY, lang);
    } catch (_) {
      /* storage unavailable: language remains in memory */
    }
  }

  function readStoredLanguage() {
    try {
      if (!global || !global.localStorage) return null;
      const stored = global.localStorage.getItem(STORAGE_KEY);
      if (stored) return normalizeLanguage(stored);
    } catch (_) { /* ignore */ }
    return null;
  }

  function setLanguage(value, options) {
    const lang = normalizeLanguage(value);
    currentLanguage = lang;
    if (docRef && docRef.documentElement) {
      docRef.documentElement.lang = lang;
      docRef.documentElement.setAttribute('data-language', lang);
    }
    if (observer) observer.disconnect();
    try {
      scan(docRef && docRef.documentElement);
      retranslateTracked();
    } finally {
      if (observer && docRef && docRef.documentElement) {
        observer.observe(docRef.documentElement, {
          subtree: true,
          childList: true,
          characterData: true,
          attributes: true,
          attributeFilter: ATTRS,
        });
      }
    }
    if (!options || options.persist !== false) persistLanguage(lang);
    if (options && options.silent) return lang;
    try {
      if (docRef && typeof docRef.dispatchEvent === 'function' && typeof CustomEvent === 'function') {
        docRef.dispatchEvent(new CustomEvent('opencapture:languagechange', { detail: { language: lang } }));
      }
    } catch (_) { /* ignore */ }
    return lang;
  }

  function init(doc, options) {
    if (!doc || !doc.documentElement) return currentLanguage;
    docRef = doc;
    const initial = (options && options.language) || readStoredLanguage() || doc.documentElement.lang || 'en';
    currentLanguage = normalizeLanguage(initial);
    doc.documentElement.lang = currentLanguage;
    doc.documentElement.setAttribute('data-language', currentLanguage);
    if (typeof MutationObserver === 'function' && !observer) {
      observer = new MutationObserver(handleMutations);
    }
    scan(doc.documentElement);
    if (observer) {
      observer.observe(doc.documentElement, {
        subtree: true,
        childList: true,
        characterData: true,
        attributes: true,
        attributeFilter: ATTRS,
      });
    }
    return currentLanguage;
  }

  // Auto-initialize in the browser. defer scripts run after parsing, so the DOM is ready.
  if (global && global.document && global.document.documentElement && typeof module !== 'object') {
    if (global.document.readyState === 'loading') {
      global.document.addEventListener('DOMContentLoaded', () => init(global.document), { once: true });
    } else {
      init(global.document);
    }
  }

  return {
    STORAGE_KEY,
    SUPPORTED,
    LANGUAGES,
    DICTIONARY,
    normalizeLanguage,
    currentLanguage: () => currentLanguage,
    setLanguage,
    init,
    t,
    translate,
    lookup,
    scan,
    languages: LANGUAGES,
  };
});
