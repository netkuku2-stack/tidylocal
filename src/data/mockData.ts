import type {
  AppSettings,
  FileAnalysisItem,
  HistoryBatch,
  OllamaStatus,
  WatchEvent,
} from "@/types";

const DOWNLOADS = "C:\\Users\\Avery\\Downloads\\Messy_Downloads";

/**
 * Realistic "messy Downloads folder" sample data so the preview table can be
 * refined immediately in browser preview mode.
 *
 * The rows mirror what the real Rust engine returns for
 * `demo-sandbox/Messy_Downloads` (see `scripts/create_demo_folder.py`):
 * Rules-tier keyword/date matches, the byte-identical `report.pdf` pair and
 * EXIF photo sorting into `Photos/YYYY/YYYY-MM/`.
 */
type MockFileSeed = Omit<FileAnalysisItem, "duplicateGroup" | "duplicateOf"> & {
  duplicateGroup?: string | null;
  duplicateOf?: string | null;
};

const RAW_FILES: MockFileSeed[] = [
  {
    id: "f-01",
    originalName: "scan_0042.pdf",
    originalPath: `${DOWNLOADS}\\scan_0042.pdf`,
    suggestedName: "2026-03-02 Invoice.pdf",
    targetFolder: "Documents\\Invoices",
    category: "pdf",
    confidence: 94,
    reason: "Matched 'invoice' in text content · date found in content",
    status: "pending",
    sizeBytes: 1_049,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-02",
    originalName: "receipt_2026-02-18.pdf",
    originalPath: `${DOWNLOADS}\\receipt_2026-02-18.pdf`,
    suggestedName: "2026-02-18 Receipt.pdf",
    targetFolder: "Documents\\Receipts",
    category: "pdf",
    confidence: 96,
    reason: "Matched 'receipt' in text content · date found in content",
    status: "pending",
    sizeBytes: 988,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-03",
    originalName: "report.pdf",
    originalPath: `${DOWNLOADS}\\report.pdf`,
    suggestedName: "2026-04-12 Report.pdf",
    targetFolder: "Documents\\Reports",
    category: "pdf",
    confidence: 96,
    reason: "Matched 'report' in text content · date found in content",
    status: "pending",
    sizeBytes: 1_012,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-04",
    originalName: "report (1).pdf",
    originalPath: `${DOWNLOADS}\\report (1).pdf`,
    suggestedName: "2026-04-12 Report.pdf",
    targetFolder: "Documents\\Reports",
    category: "pdf",
    confidence: 96,
    reason: "Matched 'report' in text content · date found in content",
    status: "pending",
    sizeBytes: 1_012,
    modifiedAt: "2026-12-15T09:12:00",
    duplicateGroup: "sha256:6880ce347f27d465",
    duplicateOf: `${DOWNLOADS}\\report.pdf`,
  },
  {
    id: "f-05",
    originalName: "contract_draft_final_v2.docx",
    originalPath: `${DOWNLOADS}\\contract_draft_final_v2.docx`,
    suggestedName: "2026-02-27 Contract.docx",
    targetFolder: "Documents\\Contracts",
    category: "document",
    confidence: 96,
    reason: "Matched 'contract' in text content · date found in content",
    status: "pending",
    sizeBytes: 1_198,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-06",
    originalName: "resume_final_v3.docx",
    originalPath: `${DOWNLOADS}\\resume_final_v3.docx`,
    suggestedName: "2026-12-15 Resume.docx",
    targetFolder: "Documents\\Resumes",
    category: "document",
    confidence: 96,
    reason: "Matched 'resume' in text content · date from file timestamp",
    status: "pending",
    sizeBytes: 1_134,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-07",
    originalName: "expenses_2026.csv",
    originalPath: `${DOWNLOADS}\\expenses_2026.csv`,
    suggestedName: "2026-01-08 Expense.csv",
    targetFolder: "Finance\\Expenses",
    category: "document",
    confidence: 86,
    reason: "Matched 'expense' in file name · date found in content",
    status: "pending",
    sizeBytes: 328,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-08",
    originalName: "lecture_notes_week3.md",
    originalPath: `${DOWNLOADS}\\lecture_notes_week3.md`,
    suggestedName: "2026-03-20 Notes.md",
    targetFolder: "Documents\\Notes",
    category: "document",
    confidence: 96,
    reason: "Matched 'notes' in text content · date found in content",
    status: "pending",
    sizeBytes: 279,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-09",
    originalName: "notes_meeting.txt",
    originalPath: `${DOWNLOADS}\\notes_meeting.txt`,
    suggestedName: "2026-05-04 Meeting Minutes.md",
    targetFolder: "Documents\\Meetings",
    category: "document",
    confidence: 96,
    reason: "Matched 'meeting minutes' in text content · date found in content",
    status: "pending",
    sizeBytes: 360,
    modifiedAt: "2026-12-15T09:12:00",
  },
  {
    id: "f-10",
    originalName: "IMG_20260315_1420.jpg",
    originalPath: `${DOWNLOADS}\\IMG_20260315_1420.jpg`,
    suggestedName: "2026-03-15 IMG 20260315 1420 - Canon EOS R6.jpg",
    targetFolder: "Photos\\2026\\2026-03",
    category: "image",
    confidence: 94,
    reason: "EXIF DateTimeOriginal + Canon EOS R6 · zero-AI photo sort",
    status: "pending",
    sizeBytes: 31_297,
    modifiedAt: "2026-03-15T14:20:00",
  },
  {
    id: "f-11",
    originalName: "IMG_4821.jpg",
    originalPath: `${DOWNLOADS}\\IMG_4821.jpg`,
    suggestedName: "2026-03-21 IMG 4821 - Canon EOS R6.jpg",
    targetFolder: "Photos\\2026\\2026-03",
    category: "image",
    confidence: 94,
    reason: "EXIF DateTimeOriginal + Canon EOS R6 · zero-AI photo sort",
    status: "pending",
    sizeBytes: 28_854,
    modifiedAt: "2026-03-21T16:05:00",
  },
  {
    id: "f-12",
    originalName: "IMG_20260402_0912.jpg",
    originalPath: `${DOWNLOADS}\\IMG_20260402_0912.jpg`,
    suggestedName: "2026-04-02 IMG 20260402 0912 - iPhone 15 Pro.jpg",
    targetFolder: "Photos\\2026\\2026-04",
    category: "image",
    confidence: 94,
    reason: "EXIF DateTimeOriginal + iPhone 15 Pro · zero-AI photo sort",
    status: "pending",
    sizeBytes: 28_659,
    modifiedAt: "2026-04-02T09:12:00",
  },
  {
    id: "f-13",
    originalName: "screenshot_2026-05-11_at_10.42.15.png",
    originalPath: `${DOWNLOADS}\\screenshot_2026-05-11_at_10.42.15.png`,
    suggestedName: "2026-05-11 Screenshot — TidyLocal dashboard.png",
    targetFolder: "Pictures\\Screenshots",
    category: "image",
    confidence: 80,
    reason: "Matched 'screenshot' in file name · PNG screenshot layout",
    status: "pending",
    sizeBytes: 48_706,
    modifiedAt: "2026-05-11T10:42:15",
  },
];

export const MOCK_FILES: FileAnalysisItem[] = RAW_FILES.map((file) => ({
  duplicateGroup: null,
  duplicateOf: null,
  similarGroup: null,
  similarOf: null,
  similarKind: null,
  contentPreview: file.reason || null,
  exifDate: null,
  exifCamera: null,
  ...file,
}));

export const MOCK_OLLAMA: OllamaStatus = {
  connected: true,
  activeModel: "llama3.2",
  availableModels: ["llama3.2", "mistral", "moondream"],
  endpoint: "http://127.0.0.1:11434",
  latencyMs: 42,
};

export const DEFAULT_SETTINGS: AppSettings = {
  ollamaEndpoint: "http://127.0.0.1:11434",
  defaultModel: "llama3.2",
  analysisMode: "rules",
  analysisModeExplicit: false,
  cloudEndpoint: "https://api.openai.com/v1",
  cloudModel: "gpt-4o-mini",
  hasCloudApiKey: false,
  cloudApiKeyMasked: null,
  recursiveScan: false,
  dryRunByDefault: true,
  autoStartWatch: false,
  theme: "dark",
  watchedFolders: [],
  minimizeToTray: true,
  watchAutoApply: true,
  hasCompletedOnboarding: false,
  renameInPlace: false,
  ocrEnabled: false,
  ocrModel: "",
  textModel: "llama3.2",
  visionModel: "",
  embeddingModel: "",
  customRules: [
    {
      id: "rule-1",
      name: "Invoices by vendor",
      enabled: true,
      match: "*invoice*.pdf",
      destination: "Documents\\Invoices",
    },
    {
      id: "rule-2",
      name: "Screenshots",
      enabled: true,
      match: "Screenshot (*).png",
      destination: "Pictures\\Screenshots",
    },
    {
      id: "rule-3",
      name: "Python scripts",
      enabled: false,
      match: "*.py",
      destination: "Code\\Scripts",
    },
  ],
};

export const MOCK_HISTORY: HistoryBatch[] = [
  {
    id: "batch-1042",
    createdAt: "2026-12-14T17:22:00",
    sourceFolder: "C:\\Users\\Avery\\Downloads\\Messy_Downloads",
    filesChanged: 12,
    model: "llama3.2",
    status: "applied",
    entries: MOCK_FILES.slice(0, 12),
  },
  {
    id: "batch-1038",
    createdAt: "2026-12-11T09:47:00",
    sourceFolder: "C:\\Users\\Avery\\Desktop\\Client Assets",
    filesChanged: 8,
    model: "mistral",
    status: "rolled-back",
    entries: MOCK_FILES.slice(2, 10),
  },
  {
    id: "batch-1031",
    createdAt: "2026-12-08T21:03:00",
    sourceFolder: "C:\\Users\\Avery\\Documents\\Scans",
    filesChanged: 5,
    model: "rules",
    status: "applied",
    entries: MOCK_FILES.slice(0, 5),
  },
];

/**
 * Browser-preview only: when Watch Mode is switched on without the Rust
 * background watcher, these events are replayed so the live activity feed can
 * still be explored in `npm run dev`. Never used in the packaged app.
 */
export const MOCK_WATCH_EVENTS: Omit<WatchEvent, "id" | "timestamp">[] = [
  {
    kind: "detected",
    folder: DOWNLOADS,
    file: "receipt_2026-06-02.pdf",
    message: "New file settled in Messy_Downloads (2s debounce)",
    batchId: null,
  },
  {
    kind: "moved",
    folder: DOWNLOADS,
    file: "receipt_2026-06-02.pdf",
    message: "2026-06-02 Receipt.pdf → Documents/Receipts",
    batchId: "watch-batch-1043",
  },
  {
    kind: "skipped",
    folder: DOWNLOADS,
    file: "ubuntu-24.04.iso.crdownload",
    message: "Partial download ignored until it finishes",
    batchId: null,
  },
];
