import 'package:flutter/material.dart';

import '../communities.dart';
import '../community_words.dart';
import '../format.dart';
import '../looked_thread.dart';
import '../node.dart';
import '../src/rust/api/osp.dart' hide CommunityCode;
import '../theme.dart';
import '../widgets/community_check.dart';
import '../widgets/empty_state.dart';
import '../widgets/person_avatar.dart';
import '../widgets/sky_bar.dart';
import 'community_budget_screen.dart';
import 'community_screen.dart';
import 'subscribe_sheet.dart';

/// Pages of a list read by themselves for what a link names.
const _forLink = 10;

/// What the routes of these pages are called, to leave them all at once.
const lookingRoute = RouteSettings(name: 'looking');

/// A community looked at without subscribing, as one node shows it (Doc 46,
/// R7). If its code is a link to a thread, that opens once it's found.
class CommunityLookScreen extends StatefulWidget {
  const CommunityLookScreen({
    super.key,
    required this.node,
    required this.code,
  });

  final HomeNode node;

  /// The community, the nodes that may show it, and what a link names.
  final CommunityCode code;

  @override
  State<CommunityLookScreen> createState() => _CommunityLookScreenState();
}

class _CommunityLookScreenState extends State<CommunityLookScreen> {
  /// The node it's read from, once one has shown it.
  String? _from;
  LookedAt? _seen;
  bool _loading = false;
  String? _error;
  String? _note;

  /// The node being asked now, before any has shown it.
  String? _asking;

  String get _id => widget.code.id;
  String get _name => _seen?.name ?? 'This community';

  @override
  void initState() {
    super.initState();
    _begin();
  }

  Future<void> _begin() async {
    await _read();
    if (_seen != null && widget.code.post != null) await _openLinked();
  }

  /// Reads it, or reads on.
  Future<void> _read() async {
    if (_loading) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final from = _from;
      final seen = from == null ? await _first() : await _look(from);
      if (mounted) {
        setState(() {
          _seen = seen;
          // It may come with a page she asks for.
          if (_linkedIn(seen) != null) _note = null;
        });
      }
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<LookedAt> _look(String from) =>
      widget.node.app.communityLook(id: _id, from: from);

  /// From the first node that shows it: the one it was read from before, if
  /// it's among them, as another would begin it again.
  Future<LookedAt> _first() async {
    var nodes = widget.code.nodes;
    final looks = await widget.node.app.communityLooks();
    final before = looks.where((l) => l.id == _id).firstOrNull?.from;
    if (before != null && nodes.contains(before)) {
      nodes = [before, ...nodes.where((n) => n != before)];
    }
    Object failed = 'no node is named for it';
    for (final node in nodes) {
      if (mounted) setState(() => _asking = node);
      try {
        final seen = await _look(node);
        _from = node;
        return seen;
      } catch (e) {
        failed = e;
      }
      if (!mounted) break;
    }
    throw failed;
  }

  LookedAtPost? _linkedIn(LookedAt seen) =>
      seen.posts.where((p) => p.id == widget.code.post).firstOrNull;

  /// Opens the thread a link names, reading on until it's there.
  Future<void> _openLinked() async {
    for (var i = 0; mounted && i < _forLink; i++) {
      final seen = _seen!;
      final post = _linkedIn(seen);
      if (post != null) return _open(post, reply: widget.code.reply);
      if (!seen.more || seen.full || _error != null) break;
      await _read();
    }
    if (mounted) setState(() => _note = notListedWords);
  }

  Future<void> _open(LookedAtPost post, {String? reply}) async {
    final subscribe = await Navigator.of(context).push(
      MaterialPageRoute<bool>(
        settings: lookingRoute,
        builder: (_) => LookedThreadScreen(
          node: widget.node,
          community: _id,
          name: _name,
          from: _from!,
          post: post,
          reply: reply,
        ),
      ),
    );
    if (subscribe ?? false) await _subscribe();
  }

  /// The sheet that says what subscribing means. If she did, this page is
  /// the community's own from then on.
  Future<void> _subscribe() async {
    final navigator = Navigator.of(context);
    final communities = widget.node.communities;
    await navigator.push(
      MaterialPageRoute<void>(
        builder: (context) => SubscribeSheet(
          communities: communities,
          code: widget.code,
          name: _seen?.name,
          openBudget: () => Navigator.push(
            context,
            MaterialPageRoute<void>(
              builder: (_) => CommunityBudgetScreen(communities: communities),
            ),
          ),
        ),
      ),
    );
    final sub = communities.find(_id);
    // Still being checked, it may come to nothing, and this page is what
    // there is.
    if (sub == null || sub.isNew || !mounted) return;
    await navigator.pushReplacement(
      MaterialPageRoute<void>(
        builder: (_) =>
            CommunityScreen(node: widget.node, id: _id, name: sub.name),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final seen = _seen;
    return Scaffold(
      appBar: SkyBar(AppBar(title: Text(seen?.name ?? 'A community'))),
      bottomNavigationBar: seen == null
          ? null
          : _SubscribeBar(words: null, onSubscribe: _subscribe),
      body: seen == null
          ? _notYet()
          : RefreshIndicator(
              onRefresh: _read,
              child: ListView.builder(
                physics: const AlwaysScrollableScrollPhysics(),
                padding: const EdgeInsets.all(Space.m),
                itemCount: seen.posts.length + 2,
                itemBuilder: (context, i) {
                  if (i == 0) return _top(seen);
                  if (i <= seen.posts.length) {
                    final post = seen.posts[i - 1];
                    return _PostTile(
                      key: ValueKey(post.id),
                      node: widget.node,
                      post: post,
                      onOpen: () => _open(post),
                    );
                  }
                  return _end(seen);
                },
              ),
            ),
    );
  }

  Widget _notYet() {
    if (_error == null) {
      return Padding(
        padding: const EdgeInsets.all(Space.l),
        child: Working(switch (_asking) {
          null => 'Asking your node…',
          final node => 'Asking ${nodeName(node)} to show it…',
        }),
      );
    }
    return ListView(
      children: [
        EmptyState(
          icon: Icons.cloud_off,
          message: widget.node.reachability == Reachability.offline
              ? "Your node can't be reached now."
              : nobodyShowedWords,
          footnote: _error,
          action: FilledButton(
            onPressed: _loading ? null : _begin,
            child: const Text('Try again'),
          ),
        ),
      ],
    );
  }

  Widget _top(LookedAt seen) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      LookingNote(name: _name),
      if (_note != null)
        Padding(
          padding: const EdgeInsets.only(bottom: Space.m),
          child: Text(_note!),
        ),
      if (seen.posts.isEmpty && !seen.more)
        const Text('No posts on that node.'),
    ],
  );

  Widget _end(LookedAt seen) => _ReadOn(
    node: widget.node,
    here: _id,
    more: seen.more,
    full: seen.full,
    label: 'More posts',
    loading: _loading,
    error: _error,
    onMore: _read,
  );
}

/// A thread of a community looked at without subscribing, or what one reply
/// of it is about. Comes back with true if she wants to subscribe.
class LookedThreadScreen extends StatefulWidget {
  const LookedThreadScreen({
    super.key,
    required this.node,
    required this.community,
    required this.name,
    required this.from,
    required this.post,
    this.reply,
  });

  final HomeNode node;
  final String community;
  final String name;

  /// The node the community was read from.
  final String from;
  final LookedAtPost post;
  final String? reply;

  @override
  State<LookedThreadScreen> createState() => _LookedThreadScreenState();
}

class _LookedThreadScreenState extends State<LookedThreadScreen> {
  LookedInThread? _seen;
  LookedThread _thread = LookedThread(const [], oneEmoji: (_) => false);
  bool _loading = false;
  String? _error;
  String? _note;

  /// The reply the page is about, if it's here. Null for the whole thread.
  String? _about;

  /// On a page about one: all that it stands under is shown too.
  bool _allAbove = false;

  /// The page was about the reply a link names, if she went on from there.
  bool _shown = false;

  @override
  void initState() {
    super.initState();
    _begin();
  }

  /// Reads its first page, and further until the reply a link names is
  /// there.
  Future<void> _begin() async {
    await _read();
    if (widget.reply == null) return;
    for (var i = 0; mounted && _about == null && i < _forLink; i++) {
      final seen = _seen;
      if (seen == null || !seen.more || seen.full || _error != null) break;
      await _read();
    }
    if (mounted && _about == null && _seen != null) {
      setState(() => _note = noLinkedReplyWords(LinkedIn.noReply));
    }
  }

  Future<void> _read() async {
    if (_loading) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    final app = widget.node.app;
    Future<LookedInThread> ask() => app.communityLookIn(
      id: widget.community,
      post: widget.post.id,
      from: widget.from,
    );
    try {
      LookedInThread seen;
      try {
        seen = await ask();
      } catch (_) {
        // What was read of a community is kept for a day, and begins again
        // when it's read from another node: then it's read from this one
        // first, as she did.
        await app.communityLook(id: widget.community, from: widget.from);
        seen = await ask();
      }
      if (!mounted) return;
      setState(() {
        _seen = seen;
        _thread = LookedThread(
          seen.replies,
          oneEmoji: (text) => app.communityOneEmoji(text: text),
        );
        // It may come with a later page than those read for it.
        if (!_shown && _thread.find(widget.reply ?? '') != null) {
          _shown = true;
          _about = widget.reply;
          _note = null;
        }
      });
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final about = _about;
    final linked = about == null ? null : _thread.find(about);
    final rows = _thread.rows(linked?.id);
    final seen = _seen;
    return Scaffold(
      appBar: SkyBar(AppBar(title: Text(widget.name))),
      bottomNavigationBar: _SubscribeBar(
        words: 'Subscribe to reply.',
        onSubscribe: () => Navigator.pop(context, true),
      ),
      body: RefreshIndicator(
        onRefresh: seen == null ? _begin : _read,
        child: ListView.builder(
          physics: const AlwaysScrollableScrollPhysics(),
          padding: const EdgeInsets.all(Space.m),
          itemCount: rows.length + 2,
          itemBuilder: (context, i) {
            if (i == 0) {
              return linked == null
                  ? _whole(context, rows.isEmpty)
                  : _aboutOne(context, linked);
            }
            if (i <= rows.length) return _tile(rows[i - 1]);
            return _ReadOn(
              node: widget.node,
              here: widget.community,
              more: seen?.more ?? false,
              full: seen?.full ?? false,
              label: 'More replies',
              loading: _loading,
              error: _error,
              onMore: seen == null ? _begin : _read,
            );
          },
        ),
      ),
    );
  }

  Widget _tile(LookedRow r, {bool linked = false}) => _ReplyTile(
    key: ValueKey(r.reply.id),
    node: widget.node,
    reply: r.reply,
    depth: r.depth,
    reactions: _thread.reactions(r.reply.id),
    linked: linked,
  );

  /// Over the whole thread: the post.
  Widget _whole(BuildContext context, bool empty) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      LookingNote(name: widget.name),
      _PostBody(node: widget.node, post: widget.post),
      _Reactions(_thread.reactions()),
      const Divider(height: Space.l),
      if (_note != null)
        Padding(
          padding: const EdgeInsets.only(bottom: Space.m),
          child: Text(_note!),
        ),
      if (empty && _seen != null && !_seen!.more)
        const Text('No replies on that node.'),
    ],
  );

  /// Over what's under the reply a link names: that one, with the post and
  /// what it stands under in a line each, as it opens for a subscriber.
  Widget _aboutOne(BuildContext context, LookedAtReply reply) {
    final above = _thread.above(reply.id);
    final post = widget.post;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        LookingNote(name: widget.name),
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.forum_outlined),
          title: Text(
            replyNotShownWords(post.notShown) ??
                (post.text.isEmpty ? shortId(post.authorIdentity) : post.text),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
          ),
          subtitle: const Text('See the whole thread'),
          trailing: const Icon(Icons.chevron_right),
          onTap: () => setState(() => _about = null),
        ),
        const Divider(height: Space.m),
        if (above.isNotEmpty && !_allAbove)
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              onPressed: () => setState(() => _allAbove = true),
              child: Text(aboveWords(above.length, more: false)),
            ),
          ),
        if (_allAbove)
          for (final r in above) _tile(LookedRow(r, 0)),
        _tile(LookedRow(reply, 0), linked: true),
        const Divider(height: Space.m),
      ],
    );
  }
}

/// What looking is, over everything that was looked at, and what her node
/// checked of it.
class LookingNote extends StatelessWidget {
  const LookingNote({super.key, required this.name});

  final String name;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    return Card(
      margin: const EdgeInsets.only(bottom: Space.m),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
            child: Text(lookingWords(name)),
          ),
          ExpansionTile(
            title: const Text("What's checked"),
            shape: const Border(),
            childrenPadding: const EdgeInsets.fromLTRB(
              Space.m,
              0,
              Space.m,
              Space.m,
            ),
            expandedCrossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final (begins, goesOn) in lookingChecked)
                Padding(
                  padding: const EdgeInsets.only(top: Space.s),
                  child: Text.rich(
                    TextSpan(
                      style: text.bodyMedium,
                      children: [
                        TextSpan(
                          text: begins,
                          style: const TextStyle(fontWeight: FontWeight.bold),
                        ),
                        TextSpan(text: goesOn),
                      ],
                    ),
                  ),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

/// Somebody there, by the start of their ID: a visitor gets no names.
class _Who extends StatelessWidget {
  const _Who({required this.node, required this.identity, required this.ms});

  final HomeNode node;
  final String identity;
  final int ms;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final name = shortId(identity);
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        PersonAvatar(
          node: node,
          name: name,
          identity: identity,
          picture: null,
          radius: 12,
        ),
        const SizedBox(width: Space.s),
        Flexible(
          child: Text.rich(
            TextSpan(
              children: [
                TextSpan(text: name, style: theme.textTheme.labelLarge),
                TextSpan(
                  text: '  ·  ${formatAgo(at(ms))}',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

/// A post's words, or what stands in for them.
class _PostBody extends StatelessWidget {
  const _PostBody({required this.node, required this.post, this.lines});

  final HomeNode node;
  final LookedAtPost post;

  /// At most this many lines of it. Null for all.
  final int? lines;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quiet = TextStyle(
      fontStyle: FontStyle.italic,
      color: theme.colorScheme.onSurfaceVariant,
    );
    if (post.notShown case final why?) {
      return Text(replyNotShownWords(why)!, style: quiet);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _Who(node: node, identity: post.authorIdentity, ms: post.placedMs),
        if (post.text.isNotEmpty) ...[
          const SizedBox(height: Space.s),
          if (lines == null)
            SelectionArea(
              child: Text(post.text, style: theme.textTheme.bodyLarge),
            )
          else
            Text(post.text, maxLines: lines, overflow: TextOverflow.ellipsis),
        ],
        if (post.files > 0) ...[
          const SizedBox(height: Space.s),
          Text(filesWords(post.files), style: quiet),
        ],
      ],
    );
  }
}

class _PostTile extends StatelessWidget {
  const _PostTile({
    super.key,
    required this.node,
    required this.post,
    required this.onOpen,
  });

  final HomeNode node;
  final LookedAtPost post;
  final VoidCallback onOpen;

  @override
  Widget build(BuildContext context) => Card(
    margin: const EdgeInsets.only(bottom: Space.s),
    clipBehavior: Clip.antiAlias,
    child: InkWell(
      onTap: onOpen,
      child: Padding(
        padding: const EdgeInsets.all(Space.m),
        child: _PostBody(node: node, post: post, lines: 5),
      ),
    ),
  );
}

/// How far each level goes in, and the last one that does.
const _step = 16.0;
const _levels = 4;

class _ReplyTile extends StatelessWidget {
  const _ReplyTile({
    super.key,
    required this.node,
    required this.reply,
    required this.depth,
    required this.reactions,
    required this.linked,
  });

  final HomeNode node;
  final LookedAtReply reply;
  final int depth;
  final List<LookedReaction> reactions;

  /// The one a link names.
  final bool linked;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final gone = replyNotShownWords(reply.notShown);
    final in_ = depth.clamp(0, _levels);
    return Padding(
      padding: EdgeInsetsDirectional.only(start: in_ * _step, bottom: Space.m),
      child: Semantics(
        container: true,
        label: linked ? 'The reply from the link' : 'Level ${depth + 1}',
        child: DecoratedBox(
          decoration: BoxDecoration(
            border: BorderDirectional(
              start: linked
                  ? BorderSide(color: theme.colorScheme.primary, width: 3)
                  : in_ == 0
                  ? BorderSide.none
                  : BorderSide(
                      color: theme.colorScheme.outlineVariant,
                      width: 2,
                    ),
            ),
          ),
          child: Padding(
            padding: EdgeInsetsDirectional.only(
              start: linked || in_ > 0 ? Space.s : 0,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (gone != null)
                  Text(
                    gone,
                    style: TextStyle(
                      fontStyle: FontStyle.italic,
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                  )
                else ...[
                  Wrap(
                    spacing: Space.s,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      _Who(
                        node: node,
                        identity: reply.authorIdentity,
                        ms: reply.publishedMs,
                      ),
                      if (standingWords(reply.checked) case final words?)
                        _Standing(reply.checked, words),
                    ],
                  ),
                  const SizedBox(height: Space.xs),
                  SelectionArea(child: Text(reply.text ?? '')),
                ],
                _Reactions(reactions),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// What a reply says its author is there. One that wasn't checked explains
/// itself when it's tapped.
class _Standing extends StatelessWidget {
  const _Standing(this.checked, this.words);

  final LookedAtStanding checked;
  final String words;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    if (checked != LookedAtStanding.unchecked) {
      return Text(words, style: theme.textTheme.labelMedium);
    }
    return TextButton(
      style: TextButton.styleFrom(visualDensity: VisualDensity.compact),
      onPressed: () => showDialog<void>(
        context: context,
        builder: (context) => AlertDialog(
          content: const Text(uncheckedWords),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: const Text('OK'),
            ),
          ],
        ),
      ),
      child: Text(words),
    );
  }
}

class _Reactions extends StatelessWidget {
  const _Reactions(this.reactions);

  final List<LookedReaction> reactions;

  @override
  Widget build(BuildContext context) => reactions.isEmpty
      ? const SizedBox.shrink()
      : Padding(
          padding: const EdgeInsets.only(top: Space.s),
          child: Wrap(
            spacing: Space.m,
            children: [
              for (final r in reactions) Text('${r.emoji} ${r.count}'),
            ],
          ),
        );
}

/// The end of a list: more of it, or why there's no more.
class _ReadOn extends StatelessWidget {
  const _ReadOn({
    required this.node,
    required this.here,
    required this.more,
    required this.full,
    required this.label,
    required this.loading,
    required this.error,
    required this.onMore,
  });

  final HomeNode node;

  /// The community on the screen.
  final String here;
  final bool more;
  final bool full;
  final String label;
  final bool loading;
  final String? error;
  final VoidCallback onMore;

  @override
  Widget build(BuildContext context) {
    if (loading) {
      return const Padding(
        padding: EdgeInsets.all(Space.l),
        child: Center(child: CircularProgressIndicator()),
      );
    }
    return Column(
      children: [
        if (error != null)
          Padding(
            padding: const EdgeInsets.all(Space.m),
            child: Text("That node didn't show more: $error"),
          ),
        if (full)
          NoRoomToLook(node: node, here: here, onRoom: onMore)
        else if (more || error != null)
          OutlinedButton(
            onPressed: onMore,
            child: Text(more ? label : 'Try again'),
          ),
      ],
    );
  }
}

/// Her node's room for looking around is used up: what takes it, each to be
/// forgotten.
class NoRoomToLook extends StatefulWidget {
  const NoRoomToLook({
    super.key,
    required this.node,
    required this.here,
    required this.onRoom,
  });

  final HomeNode node;
  final String here;

  /// There's room again, so it reads on.
  final VoidCallback onRoom;

  @override
  State<NoRoomToLook> createState() => _NoRoomToLookState();
}

class _NoRoomToLookState extends State<NoRoomToLook> {
  late Future<List<CommunityLook>> _looks = widget.node.app.communityLooks();

  Future<void> _forget(CommunityLook look) async {
    final navigator = Navigator.of(context);
    final messenger = ScaffoldMessenger.of(context);
    try {
      await widget.node.app.communityLookForget(id: look.id);
    } catch (e) {
      messenger.showSnackBar(
        SnackBar(content: Text("Couldn't forget it: ${describeError(e)}")),
      );
      return;
    }
    if (!mounted) return;
    if (look.id == widget.here) {
      // Nothing of what's on the screen is on her node any more.
      navigator.popUntil((r) => r.settings.name != lookingRoute.name);
      return;
    }
    setState(() {
      _looks = widget.node.app.communityLooks();
    });
    widget.onRoom();
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _looks,
    builder: (context, looks) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const Padding(
          padding: EdgeInsets.symmetric(vertical: Space.s),
          child: Text(noRoomToLookWords),
        ),
        for (final look in looks.data ?? const <CommunityLook>[])
          ListTile(
            contentPadding: EdgeInsets.zero,
            title: Text(look.name ?? shortId(look.id)),
            subtitle: Text(formatBytes(look.bytes)),
            trailing: TextButton(
              onPressed: () => _forget(look),
              child: const Text('Forget'),
            ),
          ),
      ],
    ),
  );
}

/// Where the field for a reply, or for a new post, would be.
class _SubscribeBar extends StatelessWidget {
  const _SubscribeBar({required this.words, required this.onSubscribe});

  final String? words;
  final VoidCallback onSubscribe;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.surfaceContainerLow,
        border: Border(top: BorderSide(color: scheme.outlineVariant)),
      ),
      child: SafeArea(
        top: false,
        child: Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Wrap(
            alignment: words == null
                ? WrapAlignment.center
                : WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: Space.m,
            children: [
              if (words case final words?) Text(words),
              FilledButton(
                onPressed: onSubscribe,
                child: const Text('Subscribe'),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
