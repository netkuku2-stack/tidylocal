import { useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Copy,
  FileText,
  Folder,
  FolderOpen,
  ListTree,
} from "lucide-react";
import { Badge } from "@/components/ui/Badge";
import { useApp } from "@/store/AppStore";
import type { FileAnalysisItem } from "@/types";

interface TreeNode {
  name: string;
  path: string;
  folders: Map<string, TreeNode>;
  files: FileAnalysisItem[];
  count: number;
}

function createNode(name: string, path: string): TreeNode {
  return { name, path, folders: new Map(), files: [], count: 0 };
}

function buildTree(files: FileAnalysisItem[]): TreeNode {
  const root = createNode("After organizing", "__root__");
  for (const file of files) {
    root.count += 1;
    let cursor = root;
    const parts = file.targetFolder.split(/[\\/]+/).filter(Boolean);
    if (parts.length === 0) {
      cursor.files.push(file);
      continue;
    }
    for (const part of parts) {
      let child = cursor.folders.get(part);
      if (!child) {
        const path = cursor.path === "__root__" ? part : `${cursor.path}/${part}`;
        child = createNode(part, path);
        cursor.folders.set(part, child);
      }
      child.count += 1;
      cursor = child;
    }
    cursor.files.push(file);
  }
  return root;
}

interface BranchProps {
  node: TreeNode;
  depth: number;
  collapsed: Set<string>;
  onToggle: (path: string) => void;
}

function Branch({ node, depth, collapsed, onToggle }: BranchProps) {
  const isRoot = node.path === "__root__";
  const closed = collapsed.has(node.path);
  const children = [...node.folders.values()].sort((a, b) =>
    a.name.localeCompare(b.name),
  );

  return (
    <div>
      <button
        type="button"
        onClick={() => onToggle(node.path)}
        aria-expanded={!closed}
        className="flex w-full items-center gap-2 rounded-md py-1.5 pr-3 text-left transition-colors hover:bg-surface-2/60"
        style={{ paddingLeft: 10 + depth * 18 }}
      >
        {closed ? (
          <ChevronRight size={12} className="shrink-0 text-ink-3" />
        ) : (
          <ChevronDown size={12} className="shrink-0 text-ink-3" />
        )}
        {closed ? (
          <Folder size={13} className="shrink-0 text-brand-2" />
        ) : (
          <FolderOpen size={13} className="shrink-0 text-brand-2" />
        )}
        <span className="truncate text-[12px] font-medium text-ink">
          {node.name}
        </span>
        <span className="ml-auto shrink-0 font-mono text-[10px] text-ink-3">
          {node.count}
        </span>
      </button>

      {!closed && (
        <div className="tl-enter">
          {children.map((child) => (
            <Branch
              key={child.path}
              node={child}
              depth={depth + 1}
              collapsed={collapsed}
              onToggle={onToggle}
            />
          ))}
          {node.files.map((file) => (
            <div
              key={file.id}
              title={`${file.originalName} → ${file.targetFolder}`}
              className="flex items-center gap-2 py-1 pr-3 text-[11.5px] text-ink-2"
              style={{ paddingLeft: 38 + depth * 18 }}
            >
              <FileText size={12} className="shrink-0 text-ink-3" />
              <span className="min-w-0 truncate">{file.suggestedName}</span>
              {file.duplicateOf && (
                <Copy
                  size={10}
                  className="shrink-0 text-warn"
                  aria-label="Duplicate copy"
                />
              )}
            </div>
          ))}
          {isRoot && children.length === 0 && node.files.length === 0 && (
            <p
              className="pb-3 text-[11.5px] text-ink-3"
              style={{ paddingLeft: 38 }}
            >
              No suggestions use a target folder yet.
            </p>
          )}
        </div>
      )}
    </div>
  );
}

export function FolderTreeView() {
  const { files, selectedIds } = useApp();
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());

  const selected = useMemo(
    () => files.filter((file) => selectedIds.has(file.id)),
    [files, selectedIds],
  );
  const tree = useMemo(() => buildTree(selected), [selected]);

  const toggle = (path: string) => {
    setCollapsed((previous) => {
      const next = new Set(previous);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const allCollapsed = collapsed.size > 0 && collapsed.size >= tree.folders.size + 1;

  return (
    <div className="tl-card overflow-hidden">
      <div className="flex flex-wrap items-center gap-3 border-b border-line bg-surface-2/60 px-4 py-3">
        <div className="flex items-center gap-2">
          <ListTree size={14} className="text-brand-2" />
          <span className="text-[11px] font-semibold uppercase tracking-[0.09em] text-ink-3">
            Resulting folder structure
          </span>
          <Badge tone="brand">{selected.length} selected</Badge>
        </div>
        <button
          type="button"
          onClick={() =>
            setCollapsed(
              allCollapsed
                ? new Set()
                : new Set([...tree.folders.values()].map((node) => node.path)),
            )
          }
          className="ml-auto rounded-md px-2 py-1 text-[10.5px] text-ink-3 transition-colors hover:bg-surface-3 hover:text-ink-2"
        >
          {allCollapsed ? "Expand all" : "Collapse all"}
        </button>
      </div>
      <div className="tl-scroll max-h-[520px] overflow-y-auto px-2 py-2">
        {selected.length === 0 ? (
          <div className="flex flex-col items-center justify-center gap-2 px-6 py-16 text-center">
            <ListTree size={20} className="text-ink-3" />
            <p className="text-[12.5px] text-ink-2">No files selected</p>
            <p className="text-[11px] text-ink-3">
              Select suggestions in the table to preview their destination tree.
            </p>
          </div>
        ) : (
          <Branch
            node={tree}
            depth={0}
            collapsed={collapsed}
            onToggle={toggle}
          />
        )}
      </div>
    </div>
  );
}
