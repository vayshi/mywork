import { writeTextFile } from '@/services/tauri';
import MarkdownEditor from '@/components/common/MarkdownEditor';

interface EditorPaneProps {
  filePath: string | null;
  fileName: string;
  /** 无选中文件时的空状态标题，复盘场景可覆盖为「每日复盘」 */
  emptyTitle?: string;
  /** 无选中文件时的空状态提示文案 */
  emptyHint?: string;
}

export default function EditorPane({
  filePath,
  fileName,
  emptyTitle = '写作室',
  emptyHint = '从左侧文件树选择一个文件开始编辑',
}: EditorPaneProps) {
  if (!filePath) {
    return (
      <div className="editor-pane">
        <div className="editor-welcome">
          <h3>{emptyTitle}</h3>
          <p>{emptyHint}</p>
        </div>
      </div>
    );
  }

  // 复用共享 MarkdownEditor：文件模式自动读盘、防抖自动保存、预览、字数统计
  return (
    <div className="editor-pane">
      <MarkdownEditor
        key={filePath}
        filePath={filePath}
        onSave={(content) => writeTextFile(filePath, content)}
        saveMode="auto"
        autoSaveDelay={1500}
        toolbar={['bold', 'italic', 'heading', 'link']}
        enablePreview
        headerSlot={<span className="editor-file-name">{fileName}</span>}
      />
    </div>
  );
}
