import 'package:flutter/material.dart';

import '../blocking.dart';
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../report.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import '../widgets/empty_state.dart';
import '../widgets/person_avatar.dart';
import '../widgets/post_card.dart';
import '../widgets/sky_bar.dart';
import '../widgets/while_seen.dart';
import 'community_screen.dart';
import 'profile_screen.dart';

/// How far she had seen a thread while it was open, told to her node once
/// she leaves it: what comes after is new the next time.
class ThreadLook {
  int? upto;

  Future<void> tell(HomeNode node, String community, String post) async {
    final seen = upto;
    if (seen == null) return;
    try {
      await node.app.communityThreadLooked(
        id: community,
        post: post,
        upto: seen,
      );
    } catch (_) {
      // What she saw shows as new once more, which does no harm.
    }
  }
}

/// Opens the thread [post] starts in [community], or what's under one reply
/// of it, and comes back once she has left it.
Future<void> openCommunityThread(
  BuildContext context,
  HomeNode node, {
  required String community,
  required String communityName,
  required String post,
  String? under,
}) async {
  final look = ThreadLook();
  await Navigator.of(context).push(
    MaterialPageRoute<void>(
      builder: (_) => CommunityThreadScreen(
        node: node,
        community: community,
        communityName: communityName,
        post: post,
        under: under,
        look: look,
      ),
    ),
  );
  // A page about one reply shows a part of the thread, and nothing of the
  // rest was seen on it.
  if (under == null) await look.tell(node, community, post);
}

/// A reply on the screen, and how deep it is there.
class _Row {
  const _Row(this.item, this.depth);

  final CommunityReplyItem item;
  final int depth;
}

/// Levels that are indented. What's under the last of them opens as a page
/// of its own.
const _levels = 4;

/// A thread of a community (Doc 46, R3): the post, and its replies under
/// what they answer. Read a page at a time, and never more than that.
class CommunityThreadScreen extends StatefulWidget {
  const CommunityThreadScreen({
    super.key,
    required this.node,
    required this.community,
    required this.communityName,
    required this.post,
    required this.look,
    this.under,
  });

  final HomeNode node;
  final String community;
  final String communityName;
  final String post;

  /// Only what's under this reply, with what it answers at the top.
  final String? under;
  final ThreadLook look;

  @override
  State<CommunityThreadScreen> createState() => _CommunityThreadScreenState();
}

class _CommunityThreadScreenState extends State<CommunityThreadScreen> {
  final _scroll = ScrollController();
  CommunityThreadView? _view;
  List<_Row> _rows = const [];
  CommunityReplyPlace? _next;
  bool _newest = false;
  bool _loading = false;
  String? _error;

  /// Replies whose answers are folded away, and those whose further
  /// answers are being read.
  final _folded = <String>{};
  final _reading = <String>{};

  /// Answers under a reply that aren't on the screen, as far as known.
  final _left = <String, int>{};

  /// The thread has something that isn't on the screen yet.
  bool _stale = false;

  bool _looking = false;
  String? _looked;

  /// On a page about one reply: the others it stands under are shown too.
  bool _allAbove = false;

  /// New replies get a key, for the button that goes to the next one.
  final _keys = <String, GlobalKey>{};
  String? _lastNew;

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

  Future<CommunityThreadView> _read({
    String? under,
    CommunityReplyPlace? after,
  }) => widget.node.app.communityThread(
    id: widget.community,
    post: widget.post,
    under: under ?? widget.under,
    newest: _newest,
    after: after,
  );

  void _take(CommunityThreadView view) {
    _view = view;
    _rows = [for (final r in view.replies) _Row(r, r.depth)];
    _next = view.next;
    _left.clear();
    for (final r in view.replies) {
      _left[r.id] = r.answersLeft;
    }
    widget.look.upto = view.upto;
    _stale = false;
    _error = null;
  }

  Future<void> _load() async {
    if (_loading) return;
    setState(() => _loading = true);
    final newest = _newest;
    try {
      final view = await _read();
      if (mounted && newest == _newest) setState(() => _take(view));
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  /// The next answers to what the page is about.
  Future<void> _more() async {
    final after = _next;
    if (_loading || after == null) return;
    setState(() => _loading = true);
    try {
      final view = await _read(after: after);
      if (!mounted) return;
      final held = _rows.map((r) => r.item.id).toSet();
      setState(() {
        _rows = [
          ..._rows,
          for (final r in view.replies)
            if (!held.contains(r.id)) _Row(r, r.depth),
        ];
        for (final r in view.replies) {
          _left[r.id] = r.answersLeft;
        }
        _next = view.next;
        _error = null;
      });
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  /// The further answers under [row], put after the ones that are here.
  Future<void> _moreUnder(_Row row) async {
    final id = row.item.id;
    if (!_reading.add(id)) return;
    setState(() {});
    try {
      final last = _lastAnswer(row);
      final view = await _read(
        under: id,
        after: last == null
            ? null
            : CommunityReplyPlace(ms: last.publishedMs, reply: last.id),
      );
      if (!mounted) return;
      final held = _rows.map((r) => r.item.id).toSet();
      final more = [
        for (final r in view.replies)
          if (!held.contains(r.id)) _Row(r, row.depth + 1 + r.depth),
      ];
      final at = _rows.indexOf(row);
      if (at < 0) return;
      setState(() {
        _rows = [
          ..._rows.sublist(0, _end(at)),
          ...more,
          ..._rows.sublist(_end(at)),
        ];
        for (final r in view.replies) {
          _left[r.id] = r.answersLeft;
        }
        final came = more.where((r) => r.depth == row.depth + 1).length;
        _left[id] = view.next == null
            ? 0
            : (_left[id]! - came).clamp(1, 1 << 30);
      });
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text("Couldn't ask your node: ${describeError(e)}"),
          ),
        );
      }
    } finally {
      _reading.remove(id);
      if (mounted) setState(() {});
    }
  }

  /// Where what's under the reply at [at] ends.
  int _end(int at) {
    var end = at + 1;
    while (end < _rows.length && _rows[end].depth > _rows[at].depth) {
      end++;
    }
    return end;
  }

  CommunityReplyItem? _lastAnswer(_Row row) {
    final at = _rows.indexOf(row);
    CommunityReplyItem? last;
    for (var i = at + 1; i < _end(at); i++) {
      if (_rows[i].depth == row.depth + 1) last = _rows[i].item;
    }
    return last;
  }

  /// Brings what's on the screen up to date where it stands. Replies that
  /// aren't here yet move nothing: a button shows them.
  Future<void> _refresh() async {
    if (_view == null || _loading) return _load();
    final CommunityThreadView view;
    final shown = _rows;
    try {
      view = await _read();
    } catch (_) {
      return;
    }
    if (!mounted || !identical(shown, _rows)) return;
    final now = {for (final r in view.replies) r.id: r};
    final held = _rows.map((r) => r.item.id).toSet();
    setState(() {
      _stale =
          view.post.replies != _view!.post.replies ||
          view.replies.any((r) => !held.contains(r.id));
      _rows = [for (final r in _rows) _Row(now[r.item.id] ?? r.item, r.depth)];
      // The counts beside the post stay those of what's on the screen.
      if (!_stale) _view = view;
    });
  }

  Future<void> _lookForMore() async {
    setState(() {
      _looking = true;
      _looked = null;
    });
    String said;
    try {
      said = lookedWords(
        await widget.node.app.communityLookForMore(
          id: widget.community,
          post: widget.post,
        ),
      );
    } catch (e) {
      said = "Couldn't look just now: ${describeError(e)}";
    }
    if (!mounted) return;
    setState(() {
      _looking = false;
      _looked = said;
    });
    await _load();
  }

  void _order(bool newest) {
    if (newest == _newest) return;
    setState(() {
      _newest = newest;
      _view = null;
      _rows = const [];
      _next = null;
      _loading = false;
    });
    _load();
  }

  /// The rows that aren't folded away.
  List<_Row> get _open {
    final open = <_Row>[];
    int? under;
    for (final row in _rows) {
      if (under != null && row.depth > under) continue;
      under = _folded.contains(row.item.id) ? row.depth : null;
      open.add(row);
    }
    return open;
  }

  /// Goes to the next reply that came since she last looked, after the
  /// last one this brought her to.
  Future<void> _toNextNew() async {
    final fresh = [
      for (final r in _rows)
        if (r.item.isNew) r.item.id,
    ];
    if (fresh.isEmpty || !_scroll.hasClients) return;
    final at = _lastNew == null ? -1 : fresh.indexOf(_lastNew!);
    final id = fresh[(at + 1) % fresh.length];
    _lastNew = id;
    if (_folded.isNotEmpty) setState(_folded.clear);
    // Only what's near the screen is built, so it goes on by a screen at a
    // time until the reply is.
    if (at + 1 >= fresh.length) _scroll.jumpTo(0);
    for (var i = 0; i < 500; i++) {
      await WidgetsBinding.instance.endOfFrame;
      if (!mounted) return;
      final there = _keys[id]?.currentContext;
      if (there != null && there.mounted) {
        await Scrollable.ensureVisible(
          there,
          duration: Motion.medium,
          alignment: 0.2,
        );
        return;
      }
      final p = _scroll.position;
      if (p.pixels >= p.maxScrollExtent) return;
      _scroll.jumpTo(
        (p.pixels + p.viewportDimension * 0.8).clamp(0, p.maxScrollExtent),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final view = _view;
    final fresh = _rows.where((r) => r.item.isNew).length;
    return Scaffold(
      appBar: SkyBar(
        AppBar(
          title: InkWell(
            onTap: () => Navigator.of(context).push(
              MaterialPageRoute<void>(
                builder: (_) => CommunityScreen(
                  node: widget.node,
                  id: widget.community,
                  name: widget.communityName,
                ),
              ),
            ),
            child: Text(widget.communityName),
          ),
          actions: [
            PopupMenuButton<bool>(
              initialValue: _newest,
              onSelected: _order,
              tooltip: 'Order of replies',
              icon: const Icon(Icons.swap_vert),
              itemBuilder: (_) => const [
                PopupMenuItem(
                  value: false,
                  child: Text('Oldest replies first'),
                ),
                PopupMenuItem(value: true, child: Text('Newest replies first')),
              ],
            ),
          ],
        ),
      ),
      floatingActionButton: fresh == 0
          ? null
          : FloatingActionButton.extended(
              onPressed: _toNextNew,
              icon: const Icon(Icons.arrow_downward),
              label: Text('$fresh new'),
              tooltip: 'Go to the next new reply',
            ),
      body: WhileSeen(
        read: _refresh,
        child: view == null
            ? _waiting()
            : Column(
                children: [
                  if (_stale)
                    Padding(
                      padding: const EdgeInsets.all(Space.s),
                      child: FilledButton(
                        onPressed: _load,
                        child: const Text('Show new replies'),
                      ),
                    ),
                  Expanded(child: _thread(context, view)),
                ],
              ),
      ),
    );
  }

  Widget _waiting() => _error == null
      ? const Center(child: CircularProgressIndicator())
      : EmptyState(
          icon: Icons.cloud_off,
          message: "Couldn't ask your node: $_error",
          action: FilledButton(
            onPressed: _load,
            child: const Text('Try again'),
          ),
        );

  Widget _thread(BuildContext context, CommunityThreadView view) {
    final rows = _open;
    return RefreshIndicator(
      onRefresh: _load,
      child: ListView.builder(
        controller: _scroll,
        physics: const AlwaysScrollableScrollPhysics(),
        padding: const EdgeInsets.only(bottom: 96),
        itemCount: rows.length + 2,
        itemBuilder: (context, i) {
          if (i == 0) return _top(context, view);
          if (i > rows.length) return _bottom(context, view);
          return _reply(context, rows[i - 1]);
        },
      ),
    );
  }

  Widget _top(BuildContext context, CommunityThreadView view) {
    final theme = Theme.of(context);
    final p = view.post;
    final lines = readingWords(view.reading);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.under == null)
          _PostHead(node: widget.node, item: p, onBlocked: _load)
        else
          _postLine(context, p),
        if (widget.under == null && view.reactions.isNotEmpty)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: Space.m),
            child: ReactionRow(
              reactions: view.reactions,
              others: view.otherReactions,
            ),
          ),
        if (p.closedMs != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.s, Space.m, 0),
            child: Row(
              children: [
                const Icon(Icons.lock_outline, size: 18),
                const SizedBox(width: Space.s),
                Expanded(child: Text(closedWords(p.closedMs!))),
              ],
            ),
          ),
        if (lines.isNotEmpty || view.reading.lookForMore || _looked != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (final line in lines)
                  Text(line, style: theme.textTheme.bodySmall),
                if (_looked != null)
                  Padding(
                    padding: const EdgeInsets.only(top: Space.xs),
                    child: Text(_looked!, style: theme.textTheme.bodyMedium),
                  ),
                if (view.reading.lookForMore)
                  TextButton(
                    onPressed: _looking ? null : _lookForMore,
                    child: Text(_looking ? 'Looking…' : 'Look for more'),
                  ),
              ],
            ),
          ),
        const Divider(height: Space.l),
        if (view.above.isNotEmpty) ...[
          if (view.above.length > 1 && !_allAbove)
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: Space.s),
              child: Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: () => setState(() => _allAbove = true),
                  child: Text(
                    aboveWords(view.above.length - 1, more: view.aboveMore),
                  ),
                ),
              ),
            ),
          if (view.aboveMore && _allAbove)
            const Padding(
              padding: EdgeInsets.symmetric(horizontal: Space.m),
              child: Text('…'),
            ),
          for (final r in _allAbove ? view.above : [view.above.last])
            CommunityReplyTile(
              node: widget.node,
              item: r,
              depth: 0,
              answers: null,
              onFold: null,
              folded: false,
            ),
          const Divider(),
        ],
        if (_rows.isEmpty && !_loading)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: Text(
              view.above.isEmpty
                  ? repliesWords(p)
                  : 'Nothing under this reply on your node.',
            ),
          ),
      ],
    );
  }

  /// The post, on a page about one of its replies.
  Widget _postLine(BuildContext context, CommunityPostItem p) {
    final gone = postGoneWords(p);
    final text = p.post?.text ?? '';
    return ListTile(
      leading: gone == null
          ? PersonAvatar(
              node: widget.node,
              name: p.author,
              identity: p.authorIdentity,
              picture: p.post?.authorPicture,
              radius: 18,
            )
          : const Icon(Icons.forum_outlined),
      title: Text(
        gone ?? (text.isEmpty ? p.author : text),
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
      ),
      subtitle: const Text('See the whole thread'),
      trailing: const Icon(Icons.chevron_right),
      onTap: () => openCommunityThread(
        context,
        widget.node,
        community: widget.community,
        communityName: widget.communityName,
        post: widget.post,
      ),
    );
  }

  Widget _bottom(BuildContext context, CommunityThreadView view) => Padding(
    padding: const EdgeInsets.all(Space.m),
    child: Column(
      children: [
        if (_error != null) Text("Couldn't ask your node: $_error"),
        if (_next != null)
          OutlinedButton(
            onPressed: _loading ? null : _more,
            child: const Text('More replies'),
          ),
      ],
    ),
  );

  Widget _reply(BuildContext context, _Row row) {
    final r = row.item;
    final folded = _folded.contains(r.id);
    final left = _left[r.id] ?? 0;
    final deep = row.depth >= _levels - 1;
    final indent = EdgeInsets.only(left: Space.m + (row.depth + 1) * _step);
    return Column(
      key: r.isNew ? _keys.putIfAbsent(r.id, GlobalKey.new) : ValueKey(r.id),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        CommunityReplyTile(
          node: widget.node,
          item: r,
          depth: row.depth,
          answers: r.answers,
          folded: folded,
          onFold: r.answers == 0
              ? null
              : () => setState(
                  () => folded ? _folded.remove(r.id) : _folded.add(r.id),
                ),
          onBlocked: _load,
        ),
        if (!folded && left > 0)
          Padding(
            padding: indent,
            child: TextButton(
              onPressed: _reading.contains(r.id)
                  ? null
                  : deep
                  ? () => openCommunityThread(
                      context,
                      widget.node,
                      community: widget.community,
                      communityName: widget.communityName,
                      post: widget.post,
                      under: r.id,
                    )
                  : () => _moreUnder(row),
              child: Text(deep ? 'Continue this thread' : moreWords(left)),
            ),
          ),
      ],
    );
  }
}

const _step = 16.0;

/// The post a thread starts from, whole, or what stands in for it.
class _PostHead extends StatelessWidget {
  const _PostHead({
    required this.node,
    required this.item,
    required this.onBlocked,
  });

  final HomeNode node;
  final CommunityPostItem item;

  /// She blocked its author.
  final VoidCallback onBlocked;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final post = item.post;
    final gone = postGoneWords(item);
    if (gone != null || post == null) {
      return Padding(
        padding: const EdgeInsets.all(Space.m),
        child: Text(
          gone ?? '',
          style: theme.textTheme.bodyLarge?.copyWith(
            fontStyle: FontStyle.italic,
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      );
    }
    final own = item.authorIdentity == node.paired?.identity;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.xs, 0),
          child: Row(
            children: [
              Expanded(
                child: InkWell(
                  onTap: () => Navigator.of(context).push(
                    MaterialPageRoute<void>(
                      builder: (_) => ProfileScreen(
                        node: node,
                        identity: item.authorIdentity,
                        name: item.author,
                      ),
                    ),
                  ),
                  child: Row(
                    children: [
                      PersonAvatar(
                        node: node,
                        name: item.author,
                        identity: item.authorIdentity,
                        picture: post.authorPicture,
                        radius: 18,
                      ),
                      const SizedBox(width: Space.s + 4),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              item.author,
                              style: theme.textTheme.titleSmall,
                              overflow: TextOverflow.ellipsis,
                            ),
                            Text(
                              [
                                formatAgo(at(item.placedMs)),
                                if (!item.confirmed) 'not confirmed yet',
                              ].join(' · '),
                              style: theme.textTheme.bodySmall,
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
              if (!own)
                _PersonMenu(
                  node: node,
                  identity: item.authorIdentity,
                  name: item.author,
                  onReport: () => openReport(reportUri(post: item.id)),
                  onBlocked: onBlocked,
                ),
            ],
          ),
        ),
        if (post.text.isNotEmpty)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: SelectionArea(
              child: Text(post.text, style: theme.textTheme.bodyLarge),
            ),
          ),
        for (final media in post.media)
          MediaTile(
            node: node,
            post: post,
            media: media,
            community: item.community,
          ),
      ],
    );
  }
}

/// One reply, where it stands in its thread.
class CommunityReplyTile extends StatelessWidget {
  const CommunityReplyTile({
    super.key,
    required this.node,
    required this.item,
    required this.depth,
    required this.answers,
    required this.folded,
    required this.onFold,
    this.onBlocked,
  });

  final HomeNode node;
  final CommunityReplyItem item;
  final int depth;

  /// Answers under it, said when they're folded away.
  final int? answers;
  final bool folded;

  /// Folds and unfolds what's under it. Null if there's nothing.
  final VoidCallback? onFold;

  /// She blocked its author, so what's on the screen has changed.
  final VoidCallback? onBlocked;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final gone = replyGoneWords(item);
    return Padding(
      padding: EdgeInsets.fromLTRB(
        Space.m + depth * _step,
        Space.xs,
        Space.xs,
        Space.xs,
      ),
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: Border(
            left: depth == 0
                ? BorderSide.none
                : BorderSide(color: theme.colorScheme.outlineVariant, width: 2),
          ),
        ),
        child: Padding(
          padding: EdgeInsets.only(left: depth == 0 ? 0 : Space.s),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Semantics(
                container: true,
                label: 'Level ${depth + 1}',
                hint: onFold == null
                    ? null
                    : folded
                    ? 'Shows its replies'
                    : 'Folds its replies away',
                child: Row(
                  children: [
                    Expanded(
                      child: InkWell(
                        onTap: onFold,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            vertical: Space.s,
                          ),
                          child: Row(
                            children: [
                              if (gone == null) ...[
                                PersonAvatar(
                                  node: node,
                                  name: item.author,
                                  identity: item.authorIdentity,
                                  picture: item.authorPicture,
                                  radius: 12,
                                ),
                                const SizedBox(width: Space.s),
                              ],
                              Flexible(
                                child: Text(
                                  gone ?? item.author,
                                  style: gone == null
                                      ? theme.textTheme.labelLarge
                                      : quiet?.copyWith(
                                          fontStyle: FontStyle.italic,
                                        ),
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                              Text(
                                '  ·  ${formatAgo(at(item.publishedMs))}',
                                style: quiet,
                              ),
                              if (item.isNew) ...[
                                const SizedBox(width: Space.s),
                                Text(
                                  'New',
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    color: theme.colorScheme.primary,
                                    fontWeight: FontWeight.bold,
                                  ),
                                ),
                              ],
                              if (folded) ...[
                                const SizedBox(width: Space.s),
                                Text('+${answers ?? ''}', style: quiet),
                              ],
                            ],
                          ),
                        ),
                      ),
                    ),
                    if (gone == null && !item.own)
                      _PersonMenu(
                        node: node,
                        identity: item.authorIdentity,
                        name: item.author,
                        onReport: () => openReport(reportUri(reply: item.id)),
                        onBlocked: onBlocked,
                      ),
                  ],
                ),
              ),
              if (item.text != null)
                Padding(
                  padding: const EdgeInsets.only(right: Space.m),
                  child: SelectionArea(child: Text(item.text!)),
                ),
              if (item.reactions.isNotEmpty)
                ReactionRow(
                  reactions: item.reactions,
                  others: item.otherReactions,
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// What can be done about somebody: blocking them, and reporting what they
/// wrote to the project, which never goes through the network.
class _PersonMenu extends StatelessWidget {
  const _PersonMenu({
    required this.node,
    required this.identity,
    required this.name,
    required this.onReport,
    this.onBlocked,
  });

  final HomeNode node;
  final String identity;
  final String name;
  final VoidCallback onReport;
  final VoidCallback? onBlocked;

  @override
  Widget build(BuildContext context) => PopupMenuButton<String>(
    tooltip: 'More about $name',
    icon: const Icon(Icons.more_horiz, size: 20),
    onSelected: (choice) async {
      if (choice == 'report') return onReport();
      if (await blockPerson(context, node, identity: identity, name: name)) {
        onBlocked?.call();
      }
    },
    itemBuilder: (_) => [
      PopupMenuItem(
        value: 'block',
        enabled: node.reachability == Reachability.online,
        child: Text('Block $name'),
      ),
      const PopupMenuItem(value: 'report', child: Text('Report')),
    ],
  );
}

/// Reactions under a post or a reply, the kind that came first first.
class ReactionRow extends StatelessWidget {
  const ReactionRow({super.key, required this.reactions, required this.others});

  final List<CommunityReaction> reactions;

  /// Reactions of more kinds than are listed.
  final int others;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: Space.xs),
      child: Wrap(
        spacing: Space.xs,
        runSpacing: Space.xs,
        crossAxisAlignment: WrapCrossAlignment.center,
        children: [
          for (final r in reactions)
            Semantics(
              label:
                  '${r.emoji}, ${r.count}'
                  '${r.own == null ? '' : ', yours among them'}',
              excludeSemantics: true,
              child: DecoratedBox(
                decoration: BoxDecoration(
                  color: r.own == null
                      ? theme.colorScheme.surfaceContainerHighest
                      : theme.colorScheme.primaryContainer,
                  borderRadius: BorderRadius.circular(Corner.l),
                ),
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: Space.s + 2,
                    vertical: Space.xs,
                  ),
                  child: Text('${r.emoji} ${r.count}'),
                ),
              ),
            ),
          if (others > 0) Text('and $others more'),
        ],
      ),
    );
  }
}
