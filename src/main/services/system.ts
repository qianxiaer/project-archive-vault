import fs from 'node:fs'
import path from 'node:path'
import { dialog, shell, type BrowserWindow } from 'electron'
import type { ActionResult, PathCheckResult } from '../../shared/types'

export function isWebUrl(target: string): boolean {
  return /^https?:\/\//i.test(target.trim()) || /^mailto:/i.test(target.trim())
}

export function checkLocationPath(rawTarget: string): PathCheckResult {
  const target = rawTarget.trim()
  if (!target) {
    return { kind: 'empty', exists: false }
  }
  if (isWebUrl(target)) {
    return { kind: 'url', exists: true }
  }
  try {
    const resolved = path.resolve(target)
    if (!fs.existsSync(resolved)) {
      return { kind: 'local', exists: false }
    }
    const stat = fs.statSync(resolved)
    return { kind: 'local', exists: true, isDirectory: stat.isDirectory() }
  } catch {
    return { kind: 'local', exists: false }
  }
}

export async function openTargetLocation(rawTarget: string): Promise<ActionResult> {
  const target = rawTarget.trim()
  if (!target) {
    return { ok: false, message: '路径或链接为空' }
  }
  if (isWebUrl(target)) {
    await shell.openExternal(target)
    return { ok: true }
  }

  const resolved = path.resolve(target)
  if (!fs.existsSync(resolved)) {
    return { ok: false, message: `本地路径不存在：${resolved}` }
  }

  const errMsg = await shell.openPath(resolved)
  if (errMsg) {
    return { ok: false, message: `打开失败：${errMsg}` }
  }
  return { ok: true }
}

export async function pickDirectoryDialog(
  win: BrowserWindow | null,
  defaultPath?: string
): Promise<string | null> {
  const options: Electron.OpenDialogOptions = {
    title: '选择本地文件夹',
    properties: ['openDirectory', 'createDirectory']
  }
  if (defaultPath && fs.existsSync(defaultPath)) {
    options.defaultPath = defaultPath
  }
  const result = win
    ? await dialog.showOpenDialog(win, options)
    : await dialog.showOpenDialog(options)

  if (result.canceled || result.filePaths.length === 0) return null
  return result.filePaths[0]
}

export async function pickFileDialog(
  win: BrowserWindow | null,
  defaultPath?: string
): Promise<string | null> {
  const options: Electron.OpenDialogOptions = {
    title: '选择本地文件',
    properties: ['openFile']
  }
  if (defaultPath && fs.existsSync(defaultPath)) {
    options.defaultPath = defaultPath
  }
  const result = win
    ? await dialog.showOpenDialog(win, options)
    : await dialog.showOpenDialog(options)

  if (result.canceled || result.filePaths.length === 0) return null
  return result.filePaths[0]
}
