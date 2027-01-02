import 'dart:async';

import 'package:flutter/material.dart';

import '../activity_notifications.dart';
import '../activity_words.dart';
import '../communities.dart';
import '../format.dart';
import '../node.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import 'community_thread_screen.dart';
import 'profile_screen.dart';
import 'reply_requests_screen.dart';
import 'sponsoring_screen.dart';
import 'subscriptions_screen.dart';
import 'suggested_writers_screen.dart';
import 'thread_screen.dart';
import 'trust_screen.dart';
import '../widgets/empty_state.dart';
import '../widgets/person_avatar.dart';
import '../widgets/sky_bar.dart';

/// Entries asked for at a time.
const activityPage = 50;

/// Activity (ADR 0038 §3): replies, likes, reshares, new followers, people
/// who say they know you, and your replies published, in one place; and,
/// while the Front Page shows, what your communities need you to know (ADR
/// 0048 §5.7) and who answered you there (Doc 46, R8). What's read is kept on the node, so every phone agrees:
/// what's shown here is marked read once it's shown, and stays marked unread
/// on screen until the next time. It's read again whenever she comes back to
/// it, from a page over it or from outside the app.
class ActivityScreen extends StatefulWidget {
  const ActivityScreen({super.key, required this.node, required this.open});

  final HomeNode node;

  /// Opens a page over this one, done once it's closed.
  final Future<void> Function(Widget screen) open;

  @override
  State<ActivityScreen> createState() => _ActivityScreenState();
}

class _ActivityScreenState extends State<ActivityScreen>
    with WidgetsBindingObserver {
  List<ActivityItem> _entries = [];
  bool _more = false;
  bool _loading = true;
  String? _error;

  bool _inBackground = false;

  /// How many reads were begun. Two can be under way, and only what the last
  /// one brings counts.
  int _reads = 0;

  /// It's to be read again as soon as she sees it: she was away when it was
  /// last read, or that failed.
  bool _due = false;

  /// When her node had last answered the app as a read failed: it's asked
  /// again once it has answered since.
  DateTime? _answered;

  HomeNode get _node => widget.node;

  /// The app is on the screen, with nothing over this page.
  bool get _seen =>
      !_inBackground && (ModalRoute.of(context)?.isCurrent ?? true);

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _node.addListener(_nodeTold);
    unawaited(clearActivityNotice());
    _node.checkStatus();
    _load();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _node.removeListener(_nodeTold);
    super.dispose();
  }

  /// The two states the app itself goes by (`HomeNode`).
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.paused) {
      _inBackground = true;
    } else if (state == AppLifecycleState.resumed && _inBackground) {
      _inBackground = false;
      _due = true;
      _readIfDue();
    }
  }

  /// Among other things, what was over this page may be gone.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _readIfDue();
  }

  /// Her node may have answered since a read failed, as while the phone's
  /// Wi-Fi was waking.
  void _nodeTold() {
    if (_node.lastContact != _answered) _readIfDue(again: true);
  }

  void _readIfDue({bool again = false}) {
    if (_due && _seen) unawaited(_load(keepEarlier: true, again: again));
  }

  /// Reads the newest entries. With [keepEarlier], the ones after them that
  /// she had asked for stay. One that fails is made [again] when her node
  /// next answers, and that once.
  Future<void> _load({bool keepEarlier = false, bool again = false}) async {
    final read = ++_reads;
    _due = false;
    setState(() => _loading = true);
    try {
      final page = await _node.app.activity(
        limit: activityPage,
        communities: _node.frontPage,
      );
      if (!mounted || read != _reads) return;
      // One of them that changed is among the newest now.
      final keys = {for (final e in page.entries) e.key};
      final last = page.entries.lastOrNull?.seq;
      final earlier = [
        if (keepEarlier && last != null)
          for (final e in _entries)
            if (e.seq < last && !keys.contains(e.key)) e,
      ];
      setState(() {
        _entries = [...page.entries, ...earlier];
        if (earlier.isEmpty) _more = page.more;
        _error = null;
      });
      // She has left meanwhile: nothing of it is taken for seen.
      if (!_seen) {
        _due = true;
        return;
      }
      unawaited(clearActivityNotice());
      await _markShown(page.entries);
    } catch (e) {
      if (!mounted || read != _reads) return;
      setState(() => _error = describeError(e));
      _due = !again;
      _answered = _node.lastContact;
    } finally {
      if (mounted && read == _reads) setState(() => _loading = false);
    }
  }

  /// Older entries; the first page's mark covered them.
  Future<void> _loadMore() async {
    if (_entries.isEmpty) return;
    setState(() => _loading = true);
    try {
      final page = await _node.app.activity(
        before: _entries.last.seq,
        limit: activityPage,
        communities: _node.frontPage,
      );
      if (!mounted) return;
      setState(() {
        _entries = [..._entries, ...page.entries];
        _more = page.more;
      });
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  /// Marks read on the node everything up to the newest entry shown. One
  /// that changes after takes a later place, and stays unread.
  Future<void> _markShown(List<ActivityItem> shown) async {
    if (shown.every((e) => e.read)) return;
    try {
      await _node.app.activityRead(
        keys: const [],
        through: shown.first.seq,
        communities: _node.frontPage,
      );
      await _node.checkStatus();
    } catch (_) {
      // Unread still; it's marked the next time it's shown.
    }
  }

  /// Opens [screen], and reads the list again once she's back: what she did
  /// there can change what's said here, an offer she accepted for one.
  Future<void> _go(Widget screen) async {
    await widget.open(screen);
    if (mounted) await _load(keepEarlier: true);
  }

  /// Opens what [e] is about.
  Future<void> _openEntry(ActivityItem e) async {
    final about = e.community;
    final post = e.post;
    // At what was answered, with its answers under it.
    if (about != null &&
        post != null &&
        (e.kind == 'community_replied' || e.kind == 'community_reacted')) {
      await openCommunityThread(
        context,
        _node,
        community: about.id,
        communityName: communityName(about.id, about.name),
        post: post,
        under: e.reply,
      );
      if (mounted) await _load(keepEarlier: true);
      return;
    }
    if (await _screenOf(e) case final screen?) await _go(screen);
  }

  /// Where [e] is dealt with, if anywhere.
  Future<Widget?> _screenOf(ActivityItem e) async {
    final node = _node;
    // Those about a post of hers open it: where it stands is under it.
    if (e.community case final about?
        when e.kind == 'sponsor_asked' || e.post == null) {
      return _community(e.kind, about.id);
    }
    switch (e.kind) {
      case 'reply' when e.waiting:
        return ReplyRequestsScreen(node: node);
      case 'knows_you':
        return TrustScreen(node: node);
      case 'followed' when e.people.isNotEmpty:
        return _profile(e.people.first);
      case 'followed':
        return null;
      default:
        final id = e.post;
        if (id == null) return null;
        final messenger = ScaffoldMessenger.of(context);
        try {
          final post = await node.app.showPost(id: id);
          // Where it stands in communities is as new as that.
          node.readNow([post]);
          return ThreadScreen(node: node, post: post);
        } catch (_) {
          messenger.showSnackBar(
            const SnackBar(content: Text("That post isn't on your node.")),
          );
          return null;
        }
    }
  }

  Widget _profile(ActivityName p) =>
      ProfileScreen(node: _node, identity: p.identity, name: p.name);

  /// Where an entry about the community [id] is dealt with: its page, but
  /// for those with a place of their own.
  Widget _community(String kind, String id) {
    final communities = _node.communities;
    return switch (kind) {
      'writer_suggested' => SuggestedWritersScreen(
        communities: communities,
        id: id,
      ),
      'sponsor_asked' => SponsorRequestsScreen(node: _node),
      // She isn't subscribed any more, so it has no page.
      'leaving_undelivered' ||
      'leaving_few_confirmed' => SubscriptionsScreen(communities: communities),
      _ => SubscriptionScreen(communities: communities, id: id),
    };
  }

  @override
  Widget build(BuildContext context) {
    final node = _node;
    final theme = Theme.of(context);
    return Scaffold(
      appBar: SkyBar(AppBar(title: const Text('Activity'))),
      body: RefreshIndicator(
        onRefresh: _load,
        child: ListenableBuilder(
          listenable: node,
          builder: (context, _) {
            final replies = node.status?.replyRequests ?? 0;
            final knows = node.status?.trustRequests ?? 0;
            return ListView(
              children: [
                // What waits for an answer, however long ago it came.
                if (replies > 0)
                  _Waiting(
                    icon: Icons.forum_outlined,
                    title: 'Replies waiting for you',
                    count: replies,
                    onTap: () => _go(ReplyRequestsScreen(node: node)),
                  ),
                if (knows > 0)
                  _Waiting(
                    icon: Icons.handshake_outlined,
                    title: 'People who say they know you',
                    count: knows,
                    onTap: () => _go(TrustScreen(node: node)),
                  ),
                if (replies + knows > 0) const Divider(),
                if (_loading && _entries.isEmpty)
                  const LinearProgressIndicator(),
                if (_error case final error?)
                  Padding(
                    padding: const EdgeInsets.all(Space.l),
                    child: Text(
                      "Couldn't load your activity: $error",
                      style: TextStyle(color: theme.colorScheme.error),
                    ),
                  ),
                if (!_loading && _error == null && _entries.isEmpty)
                  const EmptyState(
                    icon: Icons.notifications_none,
                    message:
                        'Nothing yet. Replies, likes and new followers show '
                        'up here.',
                  ),
                for (final e in _entries)
                  _EntryTile(entry: e, onTap: () => _openEntry(e)),
                if (_more)
                  Center(
                    child: TextButton(
                      onPressed: _loading ? null : _loadMore,
                      child: const Text('Earlier'),
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}

IconData _icon(ActivityItem e) => switch (e.kind) {
  'reply' || 'reply_published' => Icons.chat_bubble_outline,
  'liked' => Icons.favorite_border,
  'reshared' => Icons.repeat,
  'followed' => Icons.person_add_alt,
  'knows_you' => Icons.handshake_outlined,
  'community_replied' => Icons.forum_outlined,
  'community_reacted' => Icons.add_reaction_outlined,
  'sponsor_asked' ||
  'sponsored' ||
  'sponsored_waits' ||
  'sponsor_no' ||
  'sponsor_cant' ||
  'sponsor_busy' ||
  'sponsor_silent' => Icons.how_to_reg_outlined,
  'post_not_confirmed' => Icons.hourglass_disabled_outlined,
  'writer_offer' => Icons.edit_outlined,
  'writer_suggested' => Icons.how_to_reg_outlined,
  'membership_earned' => Icons.groups_outlined,
  'community_no_node' ||
  'community_no_room' ||
  'community_stopped' => Icons.warning_amber,
  'leaving_undelivered' || 'leaving_few_confirmed' => Icons.logout,
  _ => Icons.notifications_outlined,
};

class _EntryTile extends StatelessWidget {
  const _EntryTile({required this.entry, required this.onTap});

  final ActivityItem entry;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final quote = activityQuote(entry);
    final when = formatAgo(
      DateTime.fromMillisecondsSinceEpoch(entry.atMs.toInt()),
    );
    final opens =
        entry.kind != 'unknown' &&
        !(entry.kind == 'followed' && entry.people.isEmpty);
    final scheme = theme.colorScheme;
    final first = entry.people.firstOrNull;
    final about = entry.community;
    return ListTile(
      tileColor: entry.read ? null : scheme.primary.withValues(alpha: 0.07),
      leading: SizedBox(
        width: 44,
        height: 44,
        child: Stack(
          clipBehavior: Clip.none,
          children: [
            // Who it's from, as their star, or the community it's about;
            // someone unnamed, as a plain one.
            InitialAvatar(
              name:
                  first?.name ??
                  (about == null ? '' : communityName(about.id, about.name)),
              seed: first?.identity ?? about?.id ?? entry.kind,
              radius: 20,
            ),
            // What happened, small at the corner.
            Positioned(
              right: -2,
              bottom: -2,
              child: Container(
                padding: const EdgeInsets.all(3),
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: scheme.surfaceContainerHighest,
                  border: Border.all(color: scheme.surface, width: 2),
                ),
                child: Icon(_icon(entry), size: 12, color: scheme.primary),
              ),
            ),
            if (!entry.read)
              Positioned(
                left: -2,
                top: -2,
                child: Container(
                  width: 10,
                  height: 10,
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: scheme.tertiary,
                    border: Border.all(color: scheme.surface, width: 1.5),
                  ),
                ),
              ),
          ],
        ),
      ),
      title: Text(
        activityLine(entry),
        style: theme.textTheme.bodyLarge?.copyWith(
          fontWeight: entry.read ? FontWeight.w400 : FontWeight.w600,
        ),
      ),
      subtitle: Text(
        [?quote, when].join('\n'),
        maxLines: 3,
        overflow: TextOverflow.ellipsis,
        style: theme.textTheme.bodySmall,
      ),
      onTap: opens ? onTap : null,
    );
  }
}

class _Waiting extends StatelessWidget {
  const _Waiting({
    required this.icon,
    required this.title,
    required this.count,
    required this.onTap,
  });

  final IconData icon;
  final String title;
  final int count;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return ListTile(
      leading: Icon(icon),
      title: Text(title),
      trailing: Badge(label: Text('$count')),
      onTap: onTap,
    );
  }
}
