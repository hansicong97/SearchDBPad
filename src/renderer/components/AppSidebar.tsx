/**
 * Connection catalog for the renderer shell.
 *
 * The catalog owns presentation only. Connection, folder, drag-and-drop, and
 * menu actions continue to arrive through the typed callbacks from App.tsx.
 */

import { useState } from 'react'
import type { CSSProperties, DragEvent } from 'react'
import {
  Button,
  Dropdown,
  Empty,
  Skeleton,
  Tooltip,
  Typography
} from 'antd'
import type { MenuProps } from 'antd'
import {
  DatabaseOutlined,
  DeleteOutlined,
  EditOutlined,
  FileAddOutlined,
  FolderAddOutlined,
  FolderOutlined,
  InboxOutlined,
  MoreOutlined,
  PlayCircleOutlined,
  PlusOutlined
} from '@ant-design/icons'
import type { ConnectionFolder, SearchConnection } from '@shared/ipc'

const { Text } = Typography

interface Props {
  data: SearchConnection[]
  folders: ConnectionFolder[]
  loading: boolean
  activeId: string | null
  testingId: string | null
  onActivate: (conn: SearchConnection) => void
  onCreate: () => void
  onEdit: (conn: SearchConnection) => void
  onDelete: (conn: SearchConnection) => void
  onTest: (conn: SearchConnection) => void
  onCreateFolder: () => void
  onCreateSubfolder: (parent: ConnectionFolder) => void
  onEditFolder: (folder: ConnectionFolder) => void
  onDeleteFolder: (folder: ConnectionFolder) => void
  onMoveToFolder: (conn: SearchConnection, folderId: string | null) => void
}

const UNGROUPED_TITLE = '未分组'

interface Group {
  folderId: string | null
  title: string
  depth: number
  connections: SearchConnection[]
  folder?: ConnectionFolder
}

const indentStyle = (indent: number): CSSProperties =>
  ({ '--sdbp-indent': `${indent}px` }) as CSSProperties

export default function AppSidebar({
  data,
  folders,
  loading,
  activeId,
  testingId,
  onActivate,
  onCreate,
  onEdit,
  onDelete,
  onTest,
  onCreateFolder,
  onCreateSubfolder,
  onEditFolder,
  onDeleteFolder,
  onMoveToFolder
}: Props): JSX.Element {
  const [draggedConnId, setDraggedConnId] = useState<string | null>(null)
  const [dropTargetId, setDropTargetId] = useState<string | null>(null)

  const groups: Group[] = (() => {
    const byParent = new Map<string | null, ConnectionFolder[]>()
    for (const folder of folders) {
      const parentId = (folder.parentId ?? null) as string | null
      const siblings = byParent.get(parentId) ?? []
      siblings.push(folder)
      byParent.set(parentId, siblings)
    }

    const connectionsByFolder = new Map<string | null, SearchConnection[]>()
    for (const connection of data) {
      const folderId = (connection.folderId ?? null) as string | null
      const connections = connectionsByFolder.get(folderId) ?? []
      connections.push(connection)
      connectionsByFolder.set(folderId, connections)
    }

    const sorted = (items: ConnectionFolder[]): ConnectionFolder[] =>
      [...items].sort((a, b) => a.createdAt.localeCompare(b.createdAt))

    const result: Group[] = []
    const walk = (parentId: string | null, depth: number): void => {
      if (parentId === null) {
        result.push({
          folderId: null,
          title: UNGROUPED_TITLE,
          depth: 0,
          connections: connectionsByFolder.get(null) ?? []
        })
      }

      for (const folder of sorted(byParent.get(parentId) ?? [])) {
        result.push({
          folderId: folder.id,
          title: folder.name,
          depth,
          connections: connectionsByFolder.get(folder.id) ?? [],
          folder
        })
        walk(folder.id, depth + 1)
      }
    }

    walk(null, 0)
    return result
  })()

  const handleDragOver = (event: DragEvent<HTMLDivElement>): void => {
    event.preventDefault()
    event.dataTransfer.dropEffect = 'move'
  }

  const handleDragLeave = (targetId: string | null): void => {
    if (dropTargetId === targetId) setDropTargetId(null)
  }

  const handleDrop = (
    event: DragEvent<HTMLDivElement>,
    targetId: string | null
  ): void => {
    event.preventDefault()
    setDropTargetId(null)
    const connectionId = event.dataTransfer.getData('application/x-sdbp-conn')
    setDraggedConnId(null)
    if (!connectionId) return

    const connection = data.find((item) => item.id === connectionId)
    if (!connection) return

    const currentFolderId = (connection.folderId ?? null) as string | null
    if (currentFolderId !== targetId) onMoveToFolder(connection, targetId)
  }

  return (
    <aside className="app-sidebar" aria-label="连接目录">
      <header className="sidebar-brand">
        <div className="sidebar-brand__mark" aria-hidden="true">
          <DatabaseOutlined />
        </div>
        <div className="sidebar-brand__copy">
          <Text className="sidebar-brand__name">SearchDBPad</Text>
          <Text className="sidebar-brand__tagline">Search engine workbench</Text>
        </div>
      </header>

      <div className="sidebar-heading">
        <div className="sidebar-heading__copy">
          <h2 className="sidebar-heading__title">连接</h2>
          <span className="sidebar-heading__count">{data.length}</span>
        </div>
        <Tooltip title="新建目录">
          <Button
            type="text"
            size="small"
            className="sidebar-icon-button"
            icon={<FolderAddOutlined />}
            onClick={onCreateFolder}
            aria-label="新建目录"
          />
        </Tooltip>
      </div>

      <Button
        type="primary"
        icon={<PlusOutlined />}
        className="sidebar-create-button"
        onClick={onCreate}
        block
      >
        新建连接
      </Button>

      <div className="sidebar-scroll" role="region" aria-label="保存的连接">
        {loading && data.length === 0 ? (
          <Skeleton
            className="sidebar-skeleton"
            active
            title={false}
            paragraph={{ rows: 5 }}
          />
        ) : data.length === 0 ? (
          <Empty
            className="sidebar-empty"
            image={<DatabaseOutlined aria-hidden="true" />}
            description={
              <div className="sidebar-empty__copy">
                <Text strong>还没有保存的连接</Text>
                <Text type="secondary">
                  添加一个搜索引擎环境，开始浏览索引。
                </Text>
              </div>
            }
          >
            <Button type="link" onClick={onCreate}>
              添加第一个连接
            </Button>
          </Empty>
        ) : (
          <div className="sidebar-groups">
            {groups.map((group) => (
              <ConnectionGroup
                key={group.folderId ?? '__ungrouped__'}
                group={group}
                activeId={activeId}
                testingId={testingId}
                draggedConnId={draggedConnId}
                isDropTarget={dropTargetId === group.folderId}
                folders={folders}
                onActivate={onActivate}
                onEdit={onEdit}
                onDelete={onDelete}
                onTest={onTest}
                onEditFolder={onEditFolder}
                onDeleteFolder={onDeleteFolder}
                onCreateSubfolder={onCreateSubfolder}
                onMoveToFolder={onMoveToFolder}
                onDragStart={setDraggedConnId}
                onDragEnd={() => {
                  setDraggedConnId(null)
                  setDropTargetId(null)
                }}
                onDragOver={(event) => {
                  handleDragOver(event)
                  if (dropTargetId !== group.folderId) {
                    setDropTargetId(group.folderId)
                  }
                }}
                onDragLeave={() => handleDragLeave(group.folderId)}
                onDrop={(event) => handleDrop(event, group.folderId)}
              />
            ))}
          </div>
        )}
      </div>

      <footer className="sidebar-footer">
        <span className="status-dot status-dot--muted" aria-hidden="true" />
        <Text type="secondary">拖动连接可重新分组</Text>
      </footer>
    </aside>
  )
}

interface GroupProps {
  group: Group
  activeId: string | null
  testingId: string | null
  draggedConnId: string | null
  isDropTarget: boolean
  folders: ConnectionFolder[]
  onActivate: (conn: SearchConnection) => void
  onEdit: (conn: SearchConnection) => void
  onDelete: (conn: SearchConnection) => void
  onTest: (conn: SearchConnection) => void
  onEditFolder: (folder: ConnectionFolder) => void
  onDeleteFolder: (folder: ConnectionFolder) => void
  onCreateSubfolder: (parent: ConnectionFolder) => void
  onMoveToFolder: (conn: SearchConnection, folderId: string | null) => void
  onDragStart: (connId: string) => void
  onDragEnd: () => void
  onDragOver: (event: DragEvent<HTMLDivElement>) => void
  onDragLeave: (event: DragEvent<HTMLDivElement>) => void
  onDrop: (event: DragEvent<HTMLDivElement>) => void
}

function ConnectionGroup({
  group,
  activeId,
  testingId,
  draggedConnId,
  isDropTarget,
  folders,
  onActivate,
  onEdit,
  onDelete,
  onTest,
  onEditFolder,
  onDeleteFolder,
  onCreateSubfolder,
  onMoveToFolder,
  onDragStart,
  onDragEnd,
  onDragOver,
  onDragLeave,
  onDrop
}: GroupProps): JSX.Element {
  const indent = group.depth * 14

  return (
    <section
      className="sidebar-group"
      aria-label={`${group.title}，${group.connections.length} 个连接`}
    >
      <div
        className={`sidebar-group__header${isDropTarget ? ' is-drop-target' : ''}`}
        style={indentStyle(indent)}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
        role="group"
      >
        <span className="sidebar-group__icon" aria-hidden="true">
          {group.folder ? <FolderOutlined /> : <InboxOutlined />}
        </span>
        <span className="sidebar-group__title" title={group.title}>
          {group.title}
        </span>
        <span className="sidebar-group__count">{group.connections.length}</span>
        <span className="sidebar-group__spacer" />
        {group.folder && (
          <Dropdown
            menu={{
              items: buildFolderMenuItems({
                onCreateSubfolder: () =>
                  onCreateSubfolder(group.folder as ConnectionFolder),
                onEdit: () => onEditFolder(group.folder as ConnectionFolder),
                onDelete: () => onDeleteFolder(group.folder as ConnectionFolder)
              })
            }}
            trigger={['click']}
            placement="bottomRight"
          >
            <Button
              type="text"
              size="small"
              className="sidebar-icon-button sidebar-group__menu"
              icon={<MoreOutlined />}
              onClick={(event) => event.stopPropagation()}
              aria-label={`${group.title}目录操作`}
            />
          </Dropdown>
        )}
      </div>

      {group.connections.length === 0 ? (
        <div className="sidebar-group__empty" style={indentStyle(indent)}>
          目录为空
        </div>
      ) : (
        <div className="sidebar-group__connections">
          {group.connections.map((connection) => (
            <ConnectionRow
              key={connection.id}
              conn={connection}
              active={connection.id === activeId}
              testing={testingId === connection.id}
              isDragging={connection.id === draggedConnId}
              indent={indent}
              folders={folders}
              currentFolderId={(group.folderId ?? null) as string | null}
              onActivate={onActivate}
              onEdit={onEdit}
              onDelete={onDelete}
              onTest={onTest}
              onMoveToFolder={onMoveToFolder}
              onDragStart={onDragStart}
              onDragEnd={onDragEnd}
            />
          ))}
        </div>
      )}
    </section>
  )
}

interface RowProps {
  conn: SearchConnection
  active: boolean
  testing: boolean
  isDragging: boolean
  indent: number
  folders: ConnectionFolder[]
  currentFolderId: string | null
  onActivate: (conn: SearchConnection) => void
  onEdit: (conn: SearchConnection) => void
  onDelete: (conn: SearchConnection) => void
  onTest: (conn: SearchConnection) => void
  onMoveToFolder: (conn: SearchConnection, folderId: string | null) => void
  onDragStart: (connId: string) => void
  onDragEnd: () => void
}

function ConnectionRow({
  conn,
  active,
  testing,
  isDragging,
  indent,
  folders,
  currentFolderId,
  onActivate,
  onEdit,
  onDelete,
  onTest,
  onMoveToFolder,
  onDragStart,
  onDragEnd
}: RowProps): JSX.Element {
  const rowClassName = [
    'connection-row',
    active ? 'is-active' : '',
    isDragging ? 'is-dragging' : ''
  ]
    .filter(Boolean)
    .join(' ')

  return (
    <div
      className={rowClassName}
      style={indentStyle(indent)}
      draggable
      onDragStart={(event) => {
        event.dataTransfer.setData('application/x-sdbp-conn', conn.id)
        event.dataTransfer.effectAllowed = 'move'
        onDragStart(conn.id)
      }}
      onDragEnd={onDragEnd}
    >
      <button
        type="button"
        className="connection-row__main"
        onClick={() => {
          if (!isDragging) onActivate(conn)
        }}
        aria-current={active ? 'page' : undefined}
        aria-label={`打开连接 ${conn.name}`}
      >
        <span className="connection-row__indicator" aria-hidden="true" />
        <span className="connection-row__copy">
          <span className="connection-row__name" title={conn.name}>
            {conn.name}
          </span>
          <span className="connection-row__url" title={conn.url} translate="no">
            {conn.url}
          </span>
          {active && <span className="connection-row__active">当前工作台</span>}
        </span>
      </button>

      <Dropdown
        menu={{
          items: buildRowMenuItems({
            testing,
            currentFolderId,
            folders,
            onTest: () => onTest(conn),
            onEdit: () => onEdit(conn),
            onDelete: () => onDelete(conn),
            onMove: (folderId) => onMoveToFolder(conn, folderId)
          })
        }}
        trigger={['click']}
        placement="bottomRight"
      >
        <Button
          type="text"
          size="small"
          className="connection-row__menu sidebar-icon-button"
          icon={<MoreOutlined />}
          onClick={(event) => event.stopPropagation()}
          aria-label={`${conn.name}更多操作`}
        />
      </Dropdown>
    </div>
  )
}

function buildRowMenuItems(handlers: {
  testing: boolean
  currentFolderId: string | null
  folders: ConnectionFolder[]
  onTest: () => void
  onEdit: () => void
  onDelete: () => void
  onMove: (folderId: string | null) => void
}): NonNullable<MenuProps['items']> {
  const {
    testing,
    currentFolderId,
    folders,
    onTest,
    onEdit,
    onDelete,
    onMove
  } = handlers

  const folderItems: NonNullable<MenuProps['items']> = [
    {
      key: '__ungrouped__',
      label: UNGROUPED_TITLE,
      disabled: currentFolderId === null,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        onMove(null)
      }
    },
    ...folders.map<NonNullable<MenuProps['items']>[number]>((folder) => ({
      key: folder.id,
      label: indentLabel(folder, folders),
      disabled: currentFolderId === folder.id,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        onMove(folder.id)
      }
    }))
  ]

  return [
    {
      key: 'test',
      label: testing ? '测试中' : '测试连接',
      icon: <PlayCircleOutlined />,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        onTest()
      }
    },
    {
      key: 'edit',
      label: '编辑',
      icon: <EditOutlined />,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        onEdit()
      }
    },
    {
      key: 'move',
      label: '移动到目录',
      icon: <FileAddOutlined />,
      children: folderItems
    },
    { type: 'divider' },
    {
      key: 'delete',
      label: '删除',
      icon: <DeleteOutlined />,
      danger: true,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        onDelete()
      }
    }
  ]
}

function buildFolderMenuItems(handlers: {
  onCreateSubfolder: () => void
  onEdit: () => void
  onDelete: () => void
}): NonNullable<MenuProps['items']> {
  return [
    {
      key: 'createSubfolder',
      label: '新建子目录',
      icon: <FileAddOutlined />,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        handlers.onCreateSubfolder()
      }
    },
    { type: 'divider' },
    {
      key: 'rename',
      label: '重命名',
      icon: <EditOutlined />,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        handlers.onEdit()
      }
    },
    {
      key: 'delete',
      label: '删除',
      icon: <DeleteOutlined />,
      danger: true,
      onClick: ({ domEvent }) => {
        domEvent.stopPropagation()
        handlers.onDelete()
      }
    }
  ]
}

function indentLabel(folder: ConnectionFolder, all: ConnectionFolder[]): string {
  let depth = 0
  let cursor: string | null | undefined = folder.parentId
  const seen = new Set<string>()

  while (cursor) {
    if (seen.has(cursor)) break
    seen.add(cursor)
    const parent = all.find((item) => item.id === cursor)
    if (!parent) break
    depth += 1
    cursor = parent.parentId
  }

  return `${depth === 0 ? '' : '— '.repeat(depth)}${folder.name}`
}
