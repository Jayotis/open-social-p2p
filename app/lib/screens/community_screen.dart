import 'dart:async';

import 'package:flutter/material.dart';

import '../activity_notifications.dart' show hasActivityNotice;
import '../communities.dart';
import '../community_membership.dart' show membershipLine, offerWaitsWords;
import '../community_words.dart';
import '../format.dart';
import '../node.dart';
import '../osp_codes.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import '../widgets/community_post_list.dart';
import '../widgets/empty_state.dart';
import '../widgets/not_given.dart';
import '../widgets/show_profile.dart';
import '../widgets/sky_bar.dart';
import '../widgets/where_to_post.dart';
import '../widgets/while_seen.dart';
import 'compose_screen.dart';
import 'sponsoring_screen.dart';
import 'subscriptions_screen.dart';

/// A community's page (Doc 46, R2): where she stands there, its posts, what
/// it says of itself, and its rules. No count of members or subscribers: no
/// node knows it.
class CommunityScreen extends StatefulWidget {
  const CommunityScreen({
    super.key,
    required this.node,
    required this.id,
    required this.name,
  });

  final HomeNode node;
  final String id;

  /// Its name, or the start of its code, as the screen before had it.
  final String name;

  @override
  State<CommunityScreen> createState() => _CommunityScreenState();
}

class _CommunityScreenState extends State<CommunityScreen> {
  CommunityAboutView? _about;
  String? _error;

  /// She sponsored somebody's post here.
  bool _sponsored = false;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final about = await widget.node.app.communityAbout(id: widget.id);
      if (!mounted) return;
      setState(() {
        _about = about;
        _error = null;
      });
      unawaited(_readSponsored());
      // Where she stands there.
      unawaited(widget.node.communities.refresh());
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    }
  }

  /// Where she stands there, in one line, as her node last said. Null until
  /// it has, or where only her subscription's page can say it.
  static String? _standing(Communities c, CommunitySubscription? s) =>
      switch (s?.membership) {
        null => null,
        final m => membershipLine(
          m,
          paused: s!.state == SubscriptionState.paused,
          now: c.now,
        ),
      };

  CommunitySubscription? get _subscription =>
      widget.node.communities.find(widget.id);

  /// Her wish to be told of replies to her here, while it's on its way.
  bool? _telling;

  Future<void> _tellReplies(bool on) async {
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _telling = on);
    try {
      await widget.node.app.communityTellReplies(id: widget.id, on_: on);
      await _load();
    } catch (e) {
      messenger.showSnackBar(
        SnackBar(
          content: Text("Couldn't reach your node: ${describeError(e)}"),
        ),
      );
    } finally {
      if (mounted) setState(() => _telling = null);
    }
  }

  Future<void> _readSponsored() async {
    try {
      final given = await widget.node.app.communitySponsorships(id: widget.id);
      if (mounted) setState(() => _sponsored = given.given.isNotEmpty);
    } catch (e) {
      // The page says enough without it.
      debugPrint("Couldn't ask what she sponsored: $e");
    }
  }

  /// A new post for here, if she can post here and agrees to what goes along.
  Future<void> _newPost() async {
    final to = await pickThis(context, widget.node, widget.id);
    if (to == null || !mounted) return;
    final posted = await Navigator.of(context).push(
      MaterialPageRoute<bool>(
        builder: (_) => ComposeScreen(node: widget.node, community: to),
      ),
    );
    if (!mounted) return;
    if (posted ?? false) setState(() => _posted++);
    // Her profile went along with it.
    await _load();
  }

  /// Her new posts from here. The list begins again with each, so that she
  /// sees it in its place.
  int _posted = 0;

  String get _me => widget.node.paired?.identity ?? '';

  /// Shows her profile with what she writes here, or stops that.
  Future<void> _changeProfile(CommunityAboutView about) async {
    final bool? show;
    if (about.profile == CommunityShowsProfile.yes) {
      final stop = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: const Text('Stop showing your profile here?'),
          content: const Text(stopShowingWords),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: const Text('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: const Text('Stop showing it'),
            ),
          ],
        ),
      );
      show = stop == true ? false : null;
    } else {
      show = await askShowProfile(
        context,
        community: about.name ?? widget.name,
        identity: _me,
      );
    }
    if (show == null || !mounted) return;
    final messenger = ScaffoldMessenger.of(context);
    try {
      await widget.node.app.communityShowProfile(id: widget.id, shown: show);
    } catch (e) {
      messenger.showSnackBar(
        SnackBar(
          content: Text("Couldn't reach your node: ${describeError(e)}"),
        ),
      );
      return;
    }
    await _load();
  }

  @override
  Widget build(BuildContext context) => DefaultTabController(
    length: 3,
    child: Scaffold(
      appBar: SkyBar(
        AppBar(
          // Its name over her line, which larger letters need more room for.
          toolbarHeight: 64,
          title: ListenableBuilder(
            listenable: widget.node.communities,
            builder: (context, _) {
              final standing = _standing(
                widget.node.communities,
                _subscription,
              );
              return Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    _about?.name ?? widget.name,
                    overflow: TextOverflow.ellipsis,
                  ),
                  if (standing != null)
                    Text(
                      standing,
                      style: Theme.of(context).textTheme.bodySmall,
                      overflow: TextOverflow.ellipsis,
                    ),
                ],
              );
            },
          ),
          actions: [
            ListenableBuilder(
              listenable: widget.node,
              builder: (context, _) => IconButton(
                tooltip: 'Share',
                icon: const Icon(Icons.share_outlined),
                onPressed: widget.node.reachability == Reachability.online
                    ? () => shareInCommunity(
                        context,
                        widget.node,
                        community: widget.id,
                        name: _about?.name ?? widget.name,
                      )
                    : null,
              ),
            ),
          ],
          bottom: const TabBar(
            // Larger letters have room too.
            labelPadding: EdgeInsets.symmetric(horizontal: Space.xs),
            tabs: [
              Tab(text: 'Discussions'),
              Tab(text: 'About'),
              Tab(text: 'Rules'),
            ],
          ),
        ),
      ),
      // What she answered in a thread meanwhile shows on About.
      body: WhileSeen(
        read: _load,
        every: const Duration(minutes: 1),
        child: TabBarView(
          children: [
            CommunityPostList(
              key: ValueKey(_posted),
              node: widget.node,
              community: widget.id,
              empty: const EmptyState(
                icon: Icons.forum_outlined,
                message:
                    'No posts of this community on your node yet. They show '
                    'here as they come.',
              ),
            ),
            _page(_aboutLines),
            _page(_ruleLines),
          ],
        ),
      ),
      floatingActionButton: ListenableBuilder(
        listenable: widget.node,
        builder: (context, _) {
          final online = widget.node.reachability == Reachability.online;
          return FloatingActionButton.extended(
            tooltip: online
                ? 'New post'
                : "Can't post while your node is unreachable",
            onPressed: online ? _newPost : null,
            backgroundColor: online ? null : Theme.of(context).disabledColor,
            icon: const Icon(Icons.edit),
            label: const Text('New post'),
          );
        },
      ),
    ),
  );

  Widget _page(List<Widget> Function(BuildContext, CommunityAboutView) lines) =>
      Builder(
        builder: (context) {
          final about = _about;
          if (about == null) {
            return NotGiven(node: widget.node, error: _error, onAgain: _load);
          }
          return ListView(
            // Room for the button under the last line.
            padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 96),
            children: lines(context, about),
          );
        },
      );

  List<Widget> _aboutLines(BuildContext context, CommunityAboutView about) {
    final text = Theme.of(context).textTheme;
    final communities = widget.node.communities;
    return [
      if (about.foundedMs != null) ...[
        Text('Founded on ${formatDate(at(about.foundedMs!))}'),
        const SizedBox(height: Space.m),
      ],
      if (about.founders.isNotEmpty) ...[
        Text('Founded by', style: text.titleMedium),
        const SizedBox(height: Space.xs),
        for (final p in about.founders) Text(p.name),
        const SizedBox(height: Space.m),
      ],
      for (final line in keptWords(about))
        Padding(
          padding: const EdgeInsets.only(bottom: Space.s),
          child: Text(line),
        ),
      const SizedBox(height: Space.s),
      ListTile(
        contentPadding: EdgeInsets.zero,
        leading: const Icon(Icons.badge_outlined),
        title: const Text('Your profile here'),
        subtitle: Text(profileHereWords(about.profile, _me)),
        trailing: about.profile == CommunityShowsProfile.posted
            ? null
            : const Icon(Icons.chevron_right),
        // A post there took it along, and there's no taking that back.
        onTap: about.profile == CommunityShowsProfile.posted
            ? null
            : () => _changeProfile(about),
      ),
      if (about.tellsReplies case final tells?)
        ListenableBuilder(
          listenable: widget.node,
          builder: (context, _) => SwitchListTile(
            contentPadding: EdgeInsets.zero,
            secondary: const Icon(Icons.notifications_outlined),
            title: const Text(tellRepliesTitle),
            subtitle: Text(tellRepliesWords(notified: hasActivityNotice)),
            value: _telling ?? tells,
            onChanged:
                _telling == null &&
                    widget.node.reachability == Reachability.online
                ? _tellReplies
                : null,
          ),
        ),
      if (_sponsored)
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.how_to_reg_outlined),
          title: const Text('What you sponsored'),
          subtitle: const Text("Others' posts, and what came of each"),
          trailing: const Icon(Icons.chevron_right),
          onTap: () => Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => SponsorshipsScreen(
                node: widget.node,
                community: widget.id,
                name: about.name ?? widget.name,
              ),
            ),
          ),
        ),
      ListenableBuilder(
        listenable: communities,
        builder: (context, _) => ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.dns_outlined),
          title: const Text('Your subscription'),
          subtitle: Text(
            [
              'Your membership, what your node does for it, its room, leaving',
              if (_subscription?.membership?.offers.isNotEmpty ?? false)
                offerWaitsWords,
            ].join('\n'),
          ),
          trailing: const Icon(Icons.chevron_right),
          onTap: () => Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) =>
                  SubscriptionScreen(communities: communities, id: widget.id),
            ),
          ),
        ),
      ),
    ];
  }

  List<Widget> _ruleLines(BuildContext context, CommunityAboutView about) => [
    if (about.rules.isEmpty)
      const Text('This community was founded without written rules.')
    else
      SelectableText(about.rules),
  ];
}
