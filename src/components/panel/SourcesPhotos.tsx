import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Folder } from 'lucide-react';
import { Grid, useGridCallbackRef } from 'react-window';
import { useTranslation } from 'react-i18next';
import { useShallow } from 'zustand/react/shallow';
import clsx from 'clsx';

import { FilmstripThumbnail } from './Filmstrip';
import Text from '../ui/Text';
import { ImageFile, SelectedImage, ThumbnailAspectRatio, GroupingMode } from '../ui/AppProperties';
import { TextVariants } from '../../types/typography';
import { useEditorStore } from '../../store/useEditorStore';
import { useLibraryStore } from '../../store/useLibraryStore';
import { useSettingsStore } from '../../store/useSettingsStore';
import { useProcessStore } from '../../store/useProcessStore';

const CELL_GAP = 6;
const MIN_CELL_WIDTH = 120;
const SCROLLBAR_ROOM = 10;

const noopSetRatio = () => {};

interface SourcesPhotosProps {
  imageList: ImageFile[];
  isResizing?: boolean;
  onClearSelection?(): void;
  onContextMenu?(event: any, path: string): void;
  onEmptyAreaContextMenu?(event: any): void;
  onImageSelect?(path: string, event: any): void;
  onRequestThumbnails?(paths: string[]): void;
  onShowFolders(): void;
  style?: React.CSSProperties;
  thumbnailAspectRatio: ThumbnailAspectRatio;
}

interface CellData {
  imageList: ImageFile[];
  imageRatings: Record<string, number> | null;
  columns: number;
  selectedPath: string | undefined;
  multiSelectedSet: Set<string>;
  thumbnailAspectRatio: ThumbnailAspectRatio;
  onContextMenu?(event: any, path: string): void;
  onImageSelect?(path: string, event: any): void;
  cellSize: number;
}

const SourcesCell = ({
  columnIndex,
  rowIndex,
  style,
  imageList,
  imageRatings,
  columns,
  selectedPath,
  multiSelectedSet,
  thumbnailAspectRatio,
  onContextMenu,
  onImageSelect,
  cellSize,
}: any) => {
  const imageFile: ImageFile | undefined = imageList[rowIndex * columns + columnIndex];
  if (!imageFile) return null;

  return (
    <div style={style}>
      <div style={{ width: '100%', height: '100%', padding: CELL_GAP / 2, boxSizing: 'border-box' }}>
        <FilmstripThumbnail
          imageFile={imageFile}
          rating={imageRatings?.[imageFile.path] || 0}
          isActive={selectedPath === imageFile.path}
          isSelected={multiSelectedSet.has(imageFile.path)}
          onContextMenu={onContextMenu}
          onImageSelect={onImageSelect}
          thumbnailAspectRatio={thumbnailAspectRatio}
          itemHeight={cellSize}
          setRatio={noopSetRatio}
        />
      </div>
    </div>
  );
};

/**
 * The photos of the open folder as a vertical grid that lives in the left "Sources" panel,
 * so the bottom bar only keeps the rating, flag, colour and filter controls.
 */
export default function SourcesPhotos({
  imageList,
  isResizing,
  onClearSelection,
  onContextMenu,
  onEmptyAreaContextMenu,
  onImageSelect,
  onRequestThumbnails,
  onShowFolders,
  style,
  thumbnailAspectRatio,
}: SourcesPhotosProps) {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ height: 0, width: 0 });
  const [gridHandle, setGridHandle] = useGridCallbackRef();
  const clickTriggeredScroll = useRef(false);

  const selectedImage = useEditorStore((s) => s.selectedImage) as SelectedImage | null;
  const { imageRatings, multiSelectedPaths } = useLibraryStore(
    useShallow((s) => ({ imageRatings: s.imageRatings, multiSelectedPaths: s.multiSelectedPaths })),
  );
  const groupingMode: GroupingMode = useSettingsStore((s) => s.appSettings?.grouping) ?? 'off';
  const fullImageList = useLibraryStore((s) => (groupingMode === 'off' ? null : s.imageList));

  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const entry = entries[0];
      if (!entry) return;
      const { height, width } = entry.contentRect;
      setSize((prev) => (prev.height === height && prev.width === width ? prev : { height, width }));
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const columns = Math.max(1, Math.floor(size.width / MIN_CELL_WIDTH));
  const cellSize = Math.max(40, Math.floor((size.width - SCROLLBAR_ROOM) / columns));
  const rowCount = Math.ceil(imageList.length / columns);

  const activePath = useMemo(() => {
    const path = selectedImage?.path;
    if (!path || groupingMode === 'off') return path;
    if (path.includes('?vc=')) return path;
    if (imageList.some((img) => img.path === path)) return path;
    const selected = fullImageList?.find((img) => img.path === path);
    if (!selected?.group_id) return path;
    const primary = imageList.find((img) => img.group_id === selected.group_id && !img.is_virtual_copy);
    return primary?.path ?? path;
  }, [selectedImage?.path, imageList, fullImageList, groupingMode]);

  const selectedPathRef = useRef(selectedImage?.path);
  selectedPathRef.current = selectedImage?.path;
  const onImageSelectRef = useRef(onImageSelect);
  onImageSelectRef.current = onImageSelect;

  const handleImageSelect = useCallback((path: string, event: any) => {
    if (path !== selectedPathRef.current) clickTriggeredScroll.current = true;
    onImageSelectRef.current?.(path, event);
  }, []);

  const multiSelectedSet = useMemo(() => new Set(multiSelectedPaths), [multiSelectedPaths]);

  const cellProps: CellData = useMemo(
    () => ({
      imageList,
      imageRatings,
      columns,
      selectedPath: activePath,
      multiSelectedSet,
      thumbnailAspectRatio,
      onContextMenu,
      onImageSelect: handleImageSelect,
      cellSize,
    }),
    [
      imageList,
      imageRatings,
      columns,
      activePath,
      multiSelectedSet,
      thumbnailAspectRatio,
      onContextMenu,
      handleImageSelect,
      cellSize,
    ],
  );

  const visibleRows = useRef({ start: 0, stop: 0 });

  // Keep the open photo in view (arrow keys, or a click on a photo that is half out of sight).
  useEffect(() => {
    if (!gridHandle || !activePath) return;
    const index = imageList.findIndex((img) => img.path === activePath);
    if (index === -1) return;
    const row = Math.floor(index / columns);
    const { start, stop } = visibleRows.current;
    const fullyVisible = row > start && row < stop;
    if (clickTriggeredScroll.current) {
      clickTriggeredScroll.current = false;
      if (fullyVisible) return;
    }
    if (!fullyVisible) {
      gridHandle.scrollToRow({ index: row, align: 'smart', behavior: 'instant' });
    }
  }, [activePath, gridHandle, imageList, columns]);

  const onCellsRendered = useCallback(
    (
      visible: { rowStartIndex: number; rowStopIndex: number },
      all: { columnStartIndex: number; columnStopIndex: number; rowStartIndex: number; rowStopIndex: number },
    ) => {
      visibleRows.current = { start: visible.rowStartIndex, stop: visible.rowStopIndex };
      if (!onRequestThumbnails) return;
      const cached = useProcessStore.getState().thumbnails;
      const wanted: string[] = [];
      for (let row = all.rowStartIndex; row <= all.rowStopIndex; row++) {
        for (let col = all.columnStartIndex; col <= all.columnStopIndex; col++) {
          const img = imageList[row * columns + col];
          if (img && !cached[img.path]) wanted.push(img.path);
        }
      }
      if (wanted.length > 0) onRequestThumbnails(wanted);
    },
    [imageList, columns, onRequestThumbnails],
  );

  const handleContextMenu = (e: React.MouseEvent) => {
    const target = e.target as HTMLElement;
    if (!target.closest('button')) onEmptyAreaContextMenu?.(e);
  };

  return (
    <div
      className={clsx(
        'relative bg-bg-secondary rounded-lg shrink-0 flex flex-col h-full',
        !isResizing && 'transition-[width] duration-300 ease-in-out',
      )}
      style={style}
    >
      <div className="p-3 flex justify-between items-center shrink-0 border-b border-surface">
        <div className="flex items-baseline gap-2 min-w-0">
          <Text variant={TextVariants.title}>{t('library.folders.photosTitle', { defaultValue: 'Photos' })}</Text>
          <Text variant={TextVariants.small}>{imageList.length}</Text>
        </div>
        <button
          className="p-1.5 rounded-full hover:bg-surface transition-colors text-text-secondary hover:text-text-primary"
          onClick={onShowFolders}
          data-tooltip={t('library.folders.showFolders', { defaultValue: 'Show folders' })}
        >
          <Folder size={16} />
        </button>
      </div>
      <div
        ref={containerRef}
        className="flex-1 min-h-0 p-1"
        onClick={onClearSelection}
        onContextMenu={handleContextMenu}
      >
        {size.height > 0 && size.width > 0 && (
          <Grid
            gridRef={setGridHandle}
            defaultWidth={size.width}
            defaultHeight={size.height}
            columnCount={columns}
            columnWidth={cellSize}
            rowCount={rowCount}
            rowHeight={cellSize}
            cellComponent={SourcesCell}
            cellProps={cellProps}
            className="custom-scrollbar"
            style={{ height: size.height, width: size.width }}
            onCellsRendered={onCellsRendered}
            overscanCount={3}
          />
        )}
      </div>
    </div>
  );
}
