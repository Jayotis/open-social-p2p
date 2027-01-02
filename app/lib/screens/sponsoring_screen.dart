import 'package:flutter/material.dart';

import '../communities.dart';
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import '../widgets/empty_state.dart';
import '../widgets/not_given.dart';
import '../widgets/person_avatar.dart';
import '../widgets/sky_bar.dart';
import '../widgets/wait_for.dart';
import '../widgets/while_seen.dart';
import 'thread_screen.dart';

/// Where she's told that somebody asks her to sponsor a post, with how many
/// there are. Nothing while nobody does.
class SponsorRequestsRow extends StatefulWidget {
  const SponsorRequestsRow({super.key, required this.node, required this.open});

  final HomeNode node;
  final void Function(Widget screen) open;

  @override
  State<SponsorRequestsRow> createState() => _SponsorRequestsRowState();
}

class _SponsorRequestsRowState extends State<SponsorRequestsRow> {
  int _waiting = 0;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    if (widget.node.paired == null) return;
    try {
      final requests = await widget.node.app.sponsorRequests();
      if (mounted) setState(() => _waiting = requests.length);
    } catch (_) {
      // What it was stays until her node says.
    }
  }

  @override
  Widget build(BuildContext context) => WhileSeen(
    read: _load,
    every: const Duration(minutes: 1),
    child: _waiting == 0
        ? const SizedBox.shrink()
        : ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.how_to_reg_outlined),
            title: Text(askedOfYouWords(_waiting)),
            subtitle: const Text('Somebody asks you to sponsor it'),
            trailing: const Icon(Icons.chevron_right),
            onTap: () => widget.open(SponsorRequestsScreen(node: widget.node)),
          ),
  );
}

/// What others ask her to sponsor (Doc 46, R5): each post as it is, who asks
/// and where, and her answer.
class SponsorRequestsScreen extends StatefulWidget {
  const SponsorRequestsScreen({super.key, required this.node});

  final HomeNode node;

  @override
  State<SponsorRequestsScreen> createState() => _SponsorRequestsScreenState();
}

class _SponsorRequestsScreenState extends State<SponsorRequestsScreen> {
  List<SponsorRequest>? _all;
  String? _error;

  /// The one whose answer is on its way.
  String? _busy;

  @override
  void initState() {
    super.initState();
    _load();
  }

  /// Whether her node said what there is.
  Future<bool> _load() async {
    try {
      final all = await widget.node.app.sponsorRequests();
      await widget.node.heard();
      if (!mounted) return true;
      setState(() {
        _all = all;
        _error = null;
      });
      return true;
    } catch (e) {
      if (mounted && _all == null) setState(() => _error = describeError(e));
      return false;
    }
  }

  void _say(String words) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(words)));
  }

  static String _key(SponsorRequest r) => '${r.community}/${r.post}';

  Future<void> _sponsor(SponsorRequest r) async {
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text("Sponsor ${r.author}'s post?"),
        content: Text(sponsoringIsPublicWords(r.communityName, r.author)),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Sponsor it'),
          ),
        ],
      ),
    );
    if (yes != true || !mounted) return;
    await _answer(r, "It isn't sponsored", () async {
      final outcome = await widget.node.app.sponsorPost(
        id: r.community,
        post: r.post,
      );
      return sponsorOutcomeWords(outcome, r);
    });
  }

  Future<void> _decline(SponsorRequest r) =>
      _answer(r, "Your answer isn't sent", () async {
        await widget.node.app.declineSponsoring(id: r.community, post: r.post);
        return "${r.author} is told that you didn't take it on.";
      });

  /// Gives her [answer] to [r], says what came of it, and reads the list
  /// again. If the word of it got lost, the list knows: a request that's
  /// answered isn't in it.
  Future<void> _answer(
    SponsorRequest r,
    String failed,
    Future<String> Function() answer,
  ) async {
    setState(() => _busy = _key(r));
    String? came;
    Object? error;
    try {
      came = await answer();
    } catch (e) {
      error = e;
    }
    final read = await _load();
    if (!mounted) return;
    setState(() => _busy = null);
    final over = read && !(_all ?? []).any((q) => _key(q) == _key(r));
    _say(
      came ?? (over ? answerArrivedWords : '$failed: ${describeError(error!)}'),
    );
  }

  /// The post with its photos and its thread, from its author's node.
  Future<void> _see(SponsorRequest r) async {
    final navigator = Navigator.of(context);
    try {
      final post = await waitFor(
        context,
        "Opening the post from ${r.author}'s node…",
        () => widget.node.app.openPost(code: r.code),
      );
      if (post == null) return;
      await navigator.push(
        MaterialPageRoute<void>(
          builder: (_) => ThreadScreen(node: widget.node, post: post.value),
        ),
      );
    } catch (e) {
      _say("Couldn't open that post: ${describeError(e)}");
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: SkyBar(AppBar(title: const Text('Posts to sponsor'))),
    body: WhileSeen(
      read: _load,
      child: ListenableBuilder(
        listenable: widget.node,
        builder: (context, _) => _requests(context),
      ),
    ),
  );

  Widget _requests(BuildContext context) {
    final all = _all;
    if (all == null) {
      return NotGiven(node: widget.node, error: _error, onAgain: _load);
    }
    if (all.isEmpty) {
      return ListView(
        children: [
          EmptyState(
            icon: Icons.how_to_reg_outlined,
            message: nobodyAsksWords(
              paused: (widget.node.communities.subscriptions ?? []).any(
                (s) => s.state == SubscriptionState.paused,
              ),
            ),
          ),
        ],
      );
    }
    final online = widget.node.reachability == Reachability.online;
    return ListView(
      padding: const EdgeInsets.all(Space.m),
      children: [
        if (!online)
          const Padding(
            padding: EdgeInsets.only(bottom: Space.m),
            child: Text(sponsorLaterWords),
          ),
        for (final r in all) _card(context, r, online: online),
      ],
    );
  }

  Widget _card(BuildContext context, SponsorRequest r, {required bool online}) {
    final theme = Theme.of(context);
    final quiet = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Card(
      margin: const EdgeInsets.only(bottom: Space.m),
      child: Padding(
        padding: const EdgeInsets.all(Space.m),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                PersonAvatar(
                  node: widget.node,
                  name: r.author,
                  identity: r.authorIdentity,
                  radius: 18,
                ),
                const SizedBox(width: Space.s),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(asksYouWords(r), style: theme.textTheme.titleSmall),
                      Text(formatAgo(at(r.askedMs)), style: quiet),
                    ],
                  ),
                ),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(top: Space.s),
              child: Text(whoAsksWords(r), style: quiet),
            ),
            if (r.note.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: Space.s),
                child: Text('They write: “${r.note}”'),
              ),
            const Divider(height: Space.l),
            if (r.text.isNotEmpty)
              SelectionArea(
                child: Text(r.text, style: theme.textTheme.bodyLarge),
              ),
            TextButton(
              style: TextButton.styleFrom(padding: EdgeInsets.zero),
              onPressed: online ? () => _see(r) : null,
              child: Text(seePostWords(r.files)),
            ),
            if (r.againMs case final again?)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: Space.s),
                child: Text(sponsorAgainWords(r.communityName, again)),
              ),
            // Two lines of them with large letters.
            Wrap(
              spacing: Space.s,
              children: [
                FilledButton(
                  onPressed: !online || _busy != null || r.againMs != null
                      ? null
                      : () => _sponsor(r),
                  child: const Text('Sponsor it'),
                ),
                TextButton(
                  onPressed: !online || _busy != null
                      ? null
                      : () => _decline(r),
                  child: const Text('Not this one'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

/// The sponsorships she gave in a community, each to be withdrawn while
/// nothing was posted with it.
class SponsorshipsScreen extends StatefulWidget {
  const SponsorshipsScreen({
    super.key,
    required this.node,
    required this.community,
    required this.name,
  });

  final HomeNode node;
  final String community;
  final String name;

  @override
  State<SponsorshipsScreen> createState() => _SponsorshipsScreenState();
}

class _SponsorshipsScreenState extends State<SponsorshipsScreen> {
  SponsorshipsGiven? _given;
  String? _error;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final given = await widget.node.app.communitySponsorships(
        id: widget.community,
      );
      if (!mounted) return;
      setState(() {
        _given = given;
        _error = null;
      });
    } catch (e) {
      if (mounted && _given == null) setState(() => _error = describeError(e));
    }
  }

  Future<void> _withdraw(SponsorshipGiven s) async {
    final messenger = ScaffoldMessenger.of(context);
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Withdraw it?'),
        content: Text(withdrawSponsorshipWords(s.author)),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Withdraw'),
          ),
        ],
      ),
    );
    if (yes != true || !mounted) return;
    setState(() => _busy = true);
    try {
      await widget.node.app.withdrawSponsorship(
        id: widget.community,
        sponsorship: s.id,
      );
    } catch (e) {
      messenger.showSnackBar(
        SnackBar(content: Text("Couldn't withdraw it: ${describeError(e)}")),
      );
    }
    await _load();
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: SkyBar(AppBar(title: Text('You sponsored in ${widget.name}'))),
    body: ListenableBuilder(
      listenable: widget.node,
      builder: (context, _) => _list(context),
    ),
  );

  Widget _list(BuildContext context) {
    final given = _given;
    final online = widget.node.reachability == Reachability.online;
    return given == null
        ? NotGiven(node: widget.node, error: _error, onAgain: _load)
        : ListView(
            padding: const EdgeInsets.all(Space.m),
            children: [
              if (!online)
                const Padding(
                  padding: EdgeInsets.only(bottom: Space.m),
                  child: Text(sponsorLaterWords),
                ),
              if (given.againMs case final again?)
                Padding(
                  padding: const EdgeInsets.only(bottom: Space.m),
                  child: Text(sponsorAgainWords(widget.name, again)),
                ),
              if (given.given.isEmpty)
                const Text("You haven't sponsored a post here."),
              for (final s in given.given)
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text('A post by ${s.author}'),
                  subtitle: Text(sponsorshipWords(s)),
                  trailing: s.state != SponsorshipState.open
                      ? null
                      : TextButton(
                          onPressed: _busy || !online
                              ? null
                              : () => _withdraw(s),
                          child: const Text('Withdraw'),
                        ),
                ),
            ],
          );
  }
}
