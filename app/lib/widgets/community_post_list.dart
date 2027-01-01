import 'package:flutter/material.dart';

import '../communities.dart';
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../screens/community_screen.dart';
import '../screens/community_thread_screen.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import 'empty_state.dart';
import 'person_avatar.dart';
import 'while_seen.dart';

/// Communities' posts as her node holds them (Doc 46, R1): all of those she
/// subscribes to, or [community]'s. What comes while she reads moves
/// nothing: a button says there's something new.
class CommunityPostList extends StatefulWidget {
  const CommunityPostList({
    super.key,
    required this.node,
    this.community,
    this.header,
    this.empty,
  });

  final HomeNode node;

  /// Null for every community.
  final String? community;

  /// Above the posts, and scrolled with them.
  final Widget? header;

  /// Shown with no post, in place of the words for Joined.
  final Widget? empty;

  @override
  State<CommunityPostList> createState() => _CommunityPostListState();
}

class _CommunityPostListState extends State<CommunityPostList> {
  static const _page = 30;

  final _scroll = ScrollController();
  List<CommunityPostItem>? _posts;
  CommunityPostPlace? _next;
  late bool _newest = widget.node.newestPostsFirst;
  bool _loading = false;
  String? _error;

  /// What she had blocked when the list was last read whole.
  int _blocked = 0;

  /// The first page as it is now, if its order differs from what's shown.
  CommunityPostsPage? _waiting;

  /// When what's shown was read, if it's what the phone kept of an earlier
  /// look because the node can't be reached (Doc 46, R9).
  DateTime? _readAt;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  Future<CommunityPostsPage> _read(CommunityPostPlace? after) =>
      widget.node.app.communityPosts(
        id: widget.community,
        newest: _newest,
        after: after,
        limit: _page,
      );

  /// Reads the first page again.
  Future<void> _load() async {
    if (_loading || widget.node.paired == null) return;
    setState(() => _loading = true);
    final newest = _newest;
    final blocked = widget.node.blocked;
    // At once: finding that it doesn't answer can take a while.
    if (!_online) await _fromPhone();
    try {
      final page = await _read(null);
      if (!mounted || newest != _newest) return;
      setState(() {
        _blocked = blocked;
        _posts = page.posts;
        _next = page.next;
        _waiting = null;
        _readAt = null;
        _error = null;
      });
    } catch (e) {
      // What was kept from before says so itself.
      if (!mounted || !_online && await _fromPhone()) return;
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  bool get _online => widget.node.reachability == Reachability.online;

  /// Shows what the phone kept of Joined, if nothing newer is on the screen.
  /// Whether it is.
  Future<bool> _fromPhone() async {
    if (_readAt != null) return true;
    if (widget.community != null || _posts != null) return false;
    final kept = await widget.node.app.savedCommunityPosts();
    if (kept == null || !mounted) return false;
    setState(() {
      _posts = kept.page.posts;
      _next = null;
      _readAt = at(kept.readMs);
      _error = null;
    });
    return true;
  }

  Future<void> _more() async {
    final after = _next;
    if (_loading || after == null) return;
    setState(() => _loading = true);
    try {
      final page = await _read(after);
      if (!mounted) return;
      final held = _posts!.map(_key).toSet();
      setState(() {
        // One that moved down since the last page isn't shown twice.
        _posts = [
          ..._posts!,
          ...page.posts.where((p) => !held.contains(_key(p))),
        ];
        _next = page.next;
        _error = null;
      });
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  static String _key(CommunityPostItem p) => '${p.community}/${p.id}';

  /// What's shown is brought up to date where it stands. If the order is
  /// another now, or there's a post that isn't here, a button says so.
  Future<void> _refresh() async {
    final shown = _posts;
    if (shown == null || _loading || _readAt != null) return _load();
    // What she blocked since goes at once, and not when she asks for what's
    // new.
    if (_blocked != widget.node.blocked) return _load();
    final CommunityPostsPage page;
    try {
      page = await _read(null);
    } catch (_) {
      // The next one tries again, and the screen keeps what it has.
      return;
    }
    if (!mounted || !identical(shown, _posts)) return;
    if (shown.isEmpty) {
      // Nothing is there that could move.
      setState(() {
        _posts = page.posts;
        _next = page.next;
        _waiting = null;
        _error = null;
      });
      return;
    }
    final now = {for (final p in page.posts) _key(p): p};
    final same =
        page.posts.length <= shown.length &&
        Iterable<int>.generate(
          page.posts.length,
        ).every((i) => _key(page.posts[i]) == _key(shown[i]));
    setState(() {
      _posts = [for (final p in shown) now[_key(p)] ?? p];
      if (same) {
        _waiting = null;
      } else {
        _waiting = page;
      }
      _error = null;
    });
  }

  void _showNew() {
    final page = _waiting;
    if (page == null) return;
    setState(() {
      _posts = page.posts;
      _next = page.next;
      _waiting = null;
    });
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  void _order(bool newest) {
    if (newest == _newest) return;
    widget.node.setNewestPostsFirst(newest);
    setState(() {
      _newest = newest;
      _posts = null;
      _next = null;
      _waiting = null;
      _loading = false;
    });
    _load();
  }

  Future<void> _open(CommunityPostItem p) async {
    await openCommunityThread(
      context,
      widget.node,
      community: p.community,
      communityName: p.communityName,
      post: p.id,
    );
    if (mounted) await _refresh();
  }

  @override
  Widget build(BuildContext context) {
    final posts = _posts;
    return WhileSeen(
      read: _refresh,
      child: Stack(
        alignment: Alignment.topCenter,
        children: [
          RefreshIndicator(
            onRefresh: _load,
            child: ListView.builder(
              controller: _scroll,
              physics: const AlwaysScrollableScrollPhysics(),
              padding: const EdgeInsets.fromLTRB(Space.m, Space.s, Space.m, 96),
              itemCount: 2 + (posts?.length ?? 0),
              itemBuilder: (context, i) {
                if (i == 0) return _top(context);
                if (posts == null || i > posts.length) return _bottom(context);
                final p = posts[i - 1];
                return CommunityPostTile(
                  key: ValueKey(_key(p)),
                  node: widget.node,
                  item: p,
                  nameCommunity: widget.community == null,
                  onOpen: () => _open(p),
                );
              },
            ),
          ),
          // Over the posts once the line it stands in has gone off the top.
          ListenableBuilder(
            listenable: _scroll,
            builder: (context, _) => _waiting != null && _pastTop
                ? Padding(
                    padding: const EdgeInsets.only(top: Space.s),
                    child: _newButton(),
                  )
                : const SizedBox.shrink(),
          ),
        ],
      ),
    );
  }

  final _topKey = GlobalKey();

  /// What's above the posts is out of sight. Far down it isn't laid out.
  bool get _pastTop {
    if (!_scroll.hasClients) return false;
    final top = _topKey.currentContext?.findRenderObject() as RenderBox?;
    return _scroll.offset > (top != null && top.hasSize ? top.size.height : 0);
  }

  Widget _newButton() => FilledButton.icon(
    onPressed: _showNew,
    icon: const Icon(Icons.arrow_upward),
    label: const Text("Show what's new"),
  );

  Widget _top(BuildContext context) => Column(
    key: _topKey,
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      ?widget.header,
      if (_readAt case final read?)
        Padding(
          padding: const EdgeInsets.symmetric(vertical: Space.s),
          child: Text(
            readBeforeWords(
              read,
              away: widget.node.reachability == Reachability.offline,
            ),
          ),
        ),
      if (_posts?.isNotEmpty ?? false)
        // As high with the button as without, however large the letters are:
        // nothing moves as it comes.
        ConstrainedBox(
          constraints: const BoxConstraints(
            minHeight: kMinInteractiveDimension,
          ),
          child: Row(
            children: [
              Expanded(
                child: SizedBox(
                  height: kMinInteractiveDimension,
                  child: FittedBox(
                    fit: BoxFit.scaleDown,
                    alignment: AlignmentDirectional.centerStart,
                    child: _waiting == null ? null : _newButton(),
                  ),
                ),
              ),
              PopupMenuButton<bool>(
                initialValue: _newest,
                onSelected: _order,
                tooltip: 'Order',
                itemBuilder: (_) => const [
                  PopupMenuItem(value: false, child: Text('Latest talk first')),
                  PopupMenuItem(value: true, child: Text('Newest posts first')),
                ],
                child: Padding(
                  padding: const EdgeInsets.all(Space.s),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(_newest ? 'Newest posts' : 'Latest talk'),
                      const Icon(Icons.arrow_drop_down),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
    ],
  );

  Widget _bottom(BuildContext context) {
    final error = _error;
    if (error != null) {
      return EmptyState(
        icon: Icons.cloud_off,
        message: "Couldn't ask your node: $error",
        action: FilledButton(
          onPressed: _posts == null ? _load : _more,
          child: const Text('Try again'),
        ),
      );
    }
    final posts = _posts;
    if (posts == null) {
      return const Padding(
        padding: EdgeInsets.all(Space.l),
        child: Center(child: CircularProgressIndicator()),
      );
    }
    if (posts.isEmpty) {
      return widget.empty ??
          ListenableBuilder(
            listenable: widget.node.communities,
            builder: (context, _) {
              final subs = widget.node.communities.subscriptions;
              return EmptyState(
                icon: Icons.groups_outlined,
                message: nothingJoinedWords(
                  subscribed: subs == null || subs.isNotEmpty,
                  reading:
                      subs?.any(
                        (s) =>
                            s.catchUp != null ||
                            s.state == SubscriptionState.checking,
                      ) ??
                      false,
                ),
              );
            },
          );
    }
    if (_next == null) return const SizedBox.shrink();
    return Center(
      child: OutlinedButton(
        onPressed: _loading ? null : _more,
        child: const Text('More posts'),
      ),
    );
  }
}

/// One post in a list of communities' posts.
class CommunityPostTile extends StatelessWidget {
  const CommunityPostTile({
    super.key,
    required this.node,
    required this.item,
    required this.onOpen,
    this.nameCommunity = true,
  });

  final HomeNode node;
  final CommunityPostItem item;
  final VoidCallback onOpen;

  /// Say which community it's in.
  final bool nameCommunity;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final text = theme.textTheme;
    final quiet = text.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final post = item.post;
    final gone = postGoneWords(item);
    final fresh = newWords(item);
    return Card(
      margin: const EdgeInsets.only(bottom: Space.s),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (nameCommunity)
                InkWell(
                  onTap: () => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => CommunityScreen(
                        node: node,
                        id: item.community,
                        name: item.communityName,
                      ),
                    ),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.only(bottom: Space.s),
                    child: Text(
                      item.communityName,
                      style: text.labelLarge?.copyWith(
                        color: theme.colorScheme.primary,
                      ),
                    ),
                  ),
                ),
              if (gone != null)
                Text(
                  gone,
                  style: text.bodyMedium?.copyWith(
                    fontStyle: FontStyle.italic,
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                )
              else if (post != null) ...[
                Row(
                  children: [
                    PersonAvatar(
                      node: node,
                      name: item.author,
                      identity: item.authorIdentity,
                      picture: post.authorPicture,
                      radius: 14,
                    ),
                    const SizedBox(width: Space.s),
                    Expanded(
                      child: Text(
                        item.author,
                        style: text.titleSmall,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    Text(formatAgo(at(item.placedMs)), style: quiet),
                  ],
                ),
                if (post.text.isNotEmpty) ...[
                  const SizedBox(height: Space.s),
                  Text(post.text, maxLines: 5, overflow: TextOverflow.ellipsis),
                ],
                if (post.media.isNotEmpty) ...[
                  const SizedBox(height: Space.s),
                  _Still(
                    node: node,
                    community: item.community,
                    media: post.media,
                  ),
                ],
              ],
              const SizedBox(height: Space.s),
              Row(
                children: [
                  Icon(
                    Icons.forum_outlined,
                    size: 18,
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                  const SizedBox(width: Space.xs),
                  Flexible(child: Text(repliesWords(item), style: quiet)),
                  if (fresh != null) ...[
                    const SizedBox(width: Space.s),
                    Text(
                      fresh,
                      style: text.labelMedium?.copyWith(
                        color: theme.colorScheme.primary,
                      ),
                    ),
                  ],
                  if (item.closedMs != null) ...[
                    const SizedBox(width: Space.s),
                    Icon(
                      Icons.lock_outline,
                      size: 16,
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                    const SizedBox(width: Space.xs),
                    Text('Closed', style: quiet),
                  ],
                  if (item.paused) ...[
                    const SizedBox(width: Space.s),
                    Icon(
                      Icons.pause_circle_outline,
                      size: 16,
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                    const SizedBox(width: Space.xs),
                    Text('Paused', style: quiet),
                  ],
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The first photo of a post in a list, or its video's still, only if her
/// node has it already: a list fetches nothing. Otherwise what there is.
class _Still extends StatelessWidget {
  const _Still({
    required this.node,
    required this.community,
    required this.media,
  });

  final HomeNode node;
  final String community;
  final List<Media> media;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final first = media.first;
    final thumb = first.thumbnailBlob;
    final what = [
      if (media.any((m) => !m.isVideo)) 'photo',
      if (media.any((m) => m.isVideo)) 'video',
    ].join(' and ');
    return ClipRRect(
      borderRadius: BorderRadius.circular(Corner.s),
      child: SizedBox(
        height: 150,
        width: double.infinity,
        child: Stack(
          fit: StackFit.expand,
          children: [
            ColoredBox(color: scheme.surfaceContainerHighest),
            Center(
              child: Icon(
                first.isVideo ? Icons.movie_outlined : Icons.image_outlined,
                size: 36,
                color: scheme.outline,
                semanticLabel: 'With a $what',
              ),
            ),
            if (thumb != null && (first.stillOnNode ?? false))
              FutureBuilder<String>(
                future: node.mediaUrl(
                  thumb,
                  'image/webp',
                  community: community,
                ),
                builder: (context, url) => url.hasData
                    ? Image.network(
                        url.data!,
                        fit: BoxFit.cover,
                        errorBuilder: (_, _, _) => const SizedBox.shrink(),
                      )
                    : const SizedBox.shrink(),
              ),
            if (first.isVideo && (first.stillOnNode ?? false))
              const Center(
                child: Icon(
                  Icons.play_circle_outline,
                  size: 48,
                  color: Palette.moon,
                ),
              ),
            if (media.length > 1)
              Positioned(
                right: Space.s,
                bottom: Space.s,
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: Palette.night.withValues(alpha: 0.7),
                    borderRadius: BorderRadius.circular(Corner.s),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: Space.s,
                      vertical: 3,
                    ),
                    child: Text(
                      '${media.length}',
                      style: const TextStyle(color: Palette.moon),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
