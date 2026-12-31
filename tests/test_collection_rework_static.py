#!/usr/bin/env python3
"""整套重做固化断言：后端多收藏夹/封面模型 + 前端两个带详情菜单/长按/加入歌单。"""
import re
import sys
from pathlib import Path

APP = Path(__file__).resolve().parent.parent
PASS, FAIL = [], []


def read(rel):
    return (APP / rel).read_text(encoding='utf-8')


def rs(rel):
    return read('src-tauri/src/' + rel)


def check(name, cond, detail=''):
    (PASS if cond else FAIL).append(name)
    if not cond:
        print('FAIL', name, detail)


lib = rs('l0/library.rs')
store = rs('l1/library_store.rs')
music = rs('l5/music_commands.rs')
reg = rs('lib.rs')
h = read('src/index.html')
pj = read('src/player.js')
css = read('src/icon-buttons.css')

handlers = re.findall(r'\b(\w+)\b', re.search(r'generate_handler!\[([\s\S]*?)\]\)', reg).group(1))
defined = set(re.findall(r'pub (?:async )?fn (\w+)\s*\(', music)) | set(
    re.findall(r'pub (?:async )?fn (\w+)\s*\(', rs('l5/commands.rs')))

# ---- A 后端模型：多收藏夹与封面 ----
check('A1 收藏夹模型含名称/封面/默认标记/曲目表',
      all(x in lib for x in ('pub struct FavoriteFolder', 'pub cover: String',
                             'pub is_default: bool', 'pub tracks: BTreeMap<String, Favorite>',
                             'DEFAULT_FOLDER_ID', 'DEFAULT_FOLDER_NAME')))
check('A2 LibraryBook 加 folders，旧 favorites 仅作迁移输入',
      'pub folders: BTreeMap<String, FavoriteFolder>' in lib
      and '旧代次的展平收藏' in lib and 'ensure_default_folder' in lib)
check('A3 一首曲目可属多个夹；红心取消 = 从所有夹移出',
      all(x in lib for x in ('pub fn star_into(', 'pub fn unstar_everywhere(',
                             'pub fn folder_ids_of(', 'pub fn has_favorite_in_any_folder('))
      and 'pub fn all_favorites(' in lib)
check('A4 默认夹不可删，装配时迁移旧收藏并落盘',
      'Some(f) if f.is_default => false' in lib
      and 'let changed = book.ensure_default_folder(&stamp);' in store
      and 'if changed {\n            write_book_atomic(&path, &book)?;' in store)
check('A5 歌单封面：建单带封面 + 可改封面',
      all(x in lib for x in ('pub cover: String', 'pub fn set_playlist_cover('))
      and all(x in store for x in ('create_playlist_with_cover', 'set_playlist_cover'))
      and 'b.set_playlist_cover(&id, cover, &stamp);' in store)
check('A6 歌单与收藏独立：歌单曲目不必是收藏',
      'pub fn add_track(&mut self, id: &str, track: TrackRef, at: &str) -> bool' in lib
      and '歌单与收藏独立' in store)

# ---- B 命令面 ----
NEW = ['collection_folder_list', 'collection_folder_create', 'collection_folder_rename',
       'collection_folder_delete', 'collection_folder_set_cover', 'favorite_add_to',
       'favorite_remove_from', 'favorite_folders_of', 'playlist_create_with', 'playlist_set_cover']
check('B1 新增 10 条命令均定义且注册，总数 96',
      len(handlers) == 96 and all(x in handlers and x in defined for x in NEW))
check('B2 旧命令名保持兼容（favorite_add/remove、playlist_*）',
      all(x in handlers for x in ('favorite_add', 'favorite_remove', 'favorite_list',
                                  'playlist_create', 'playlist_add_track', 'playlist_list')))
check('B3 单击收藏进默认夹、点红心从所有夹移出',
      'let fid = b.default_folder_id();' in store and 'b.unstar_everywhere(id, &now_stamp())' in store)
check('B4 library_stats 暴露收藏夹数',
      'pub folders: usize' in music and 'let (favorites, folders, playlists, tracks)' in music)

# ---- C 前端：我的歌单整套重做 ----
check('C1 导航改为「我的歌单」，无「自建歌单」',
      'id="plNavPlaylists" data-lib-tab="playlists">我的歌单</button>' in h and '自建歌单' not in h)
check('C2 新建歌单可自定义名称与封面（曲目封面或上传压缩图）',
      all(x in h for x in ('id="plPlaylistName"', 'id="plPlaylistCoverPreview"',
                           'id="plBtnCoverFromTrack"', 'id="plBtnUploadCover"', 'id="plPlaylistCoverFile"'))
      and all(x in pj for x in ('function compressImageFile(', 'createPlaylistWithCover',
                                'playlist_create_with', 'function applyPlaylistCover(', "state.playlistCoverDraft = cover")))
check('C3 歌单卡片带封面/名称/曲目数/更新时间',
      all(x in pj for x in ('function renderMyPlaylists()', 'pl-folder-cover', 'pl-folder-name',
                            '(p.tracks || []).length', 'fmtDate(p.updated_at'))
      and 'pl-folder-grid' in css)
check('C4 多收藏夹：可创建多个、可自定义封面',
      all(x in h for x in ('id="plFolderPanel"', 'id="plFolderGrid"', 'id="plFolderName"',
                           'id="plBtnCreateFolder"', 'id="plFolderCoverFile"'))
      and all(x in pj for x in ('function createFolder()', 'function refreshFolders()',
                                'function renderFolderGrid()', 'collection_folder_create',
                                'collection_folder_set_cover')))

check('C5 四个后端命令均有真实前端入口（重命名收藏夹/歌单详情/设置歌单封面/判断单曲已收藏）',
      all(x in pj for x in ('collection_folder_rename', 'playlist_detail', 'playlist_set_cover',
                                'favorite_has', 'async function saveCollectionDialog()', 'async function openPlaylistById(',
                                'async function applyPlaylistCover(', 'async function verifyFavoriteHas()', 'void verifyFavoriteHas();')))

check('C5b 上传的位图封面可用于弹窗预览、歌单卡片与收藏夹卡片', all(x in pj for x in (
      'data:image\\/(?:png|jpe?g|webp|gif);base64,[a-z0-9+/=]+$', 'const src = coverOf(value);',
      'const src = collectionCover(p);', 'function collectionCover(holder)')))

# ---- D 两个带详情的选择菜单 ----
check('D1 返回栏目与详情框各有一个「加入歌单」图形按钮',
      all(x in pj for x in ("mkIco('pl-row-add', 'collection-add'", 'function openAddToPlaylistMenu('))
      and 'id="plBtnAddToPlaylistCurrent"' in h and 'ico-collection-add' in h)
check('D2 两个菜单均为带封面/名称/曲目数的 role=menu 浮层',
      all(x in h for x in ('id="plAddToPlaylistMenu" role="menu"', 'id="plFavFolderMenu" role="menu"'))
      and all(x in pj for x in ('function menuCard(', 'sg-pick-cover', 'sg-pick-title',
                                'sg-pick-sub', 'sg-pick-badge'))
      and 'sg-pick-menu' in css)
check('D3 选歌单菜单按归属禁用重复加入，选夹菜单按归属切换增/删',
      all(x in pj for x in ('item.disabled = !!has;', "item.dataset.has = has ? '1' : '';",
                            "const cmd = choice.dataset.has ? 'favorite_remove_from' : 'favorite_add_to';",
                            'function applyPick(')))
check('D4 菜单点击外部/Esc 关闭，切歌单/收藏后刷新',
      'closePickMenu()' in pj and "e.key === 'Escape'" in pj)

# ---- E 长按与心形语义 ----
check('E1 按住计时 500ms 判定长按，事件委托不随重渲染丢失',
      all(x in pj for x in ('function installLongPress()', "setTimeout(() => {", '}, 500);',
                            "document.addEventListener('pointerdown'", 'function favButtonOf('))
      and 'installLongPress();' in pj)
check('E2 长按后抑制紧随 click，不误触默认收藏',
      all(x in pj for x in ('state.suppressFavClick = true;', 'state.suppressFavClick = false;',
                            'e.preventDefault(); e.stopPropagation();', '}, true)')))
check('E3 空心单击进默认夹，红心单击从所有夹移出',
      all(x in pj for x in ("await favoriteCurrent(state.favoriteIds.has(t.id));",
                            "'favorite_remove' : 'favorite_add'", '已从所有收藏夹移出', '已收藏进默认收藏夹')))
check('E4 一首曲目可加入多个收藏夹',
      'favorite_add_to' in pj and 'favorite_folders_of' in pj and '已加入该收藏夹' in pj)

print(f'\n整套重做断言: {len(PASS)} PASS / {len(FAIL)} FAIL')
for f in FAIL:
    print('  -', f)
sys.exit(1 if FAIL else 0)
