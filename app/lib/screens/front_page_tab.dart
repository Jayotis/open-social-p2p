import 'package:flutter/material.dart';

import '../format.dart';
import '../node.dart';
import '../src/rust/api/osp.dart';
import '../theme.dart';
import '../widgets/community_post_list.dart';
import '../widgets/empty_state.dart';
import '../widgets/person_tile.dart';
import '../widgets/post_card.dart';
import '../widgets/sky_bar.dart';
import 'community_look_screen.dart';
import 'sponsoring_screen.dart';
import 'subscriptions_screen.dart';

/// The Front Page (ADR 0046 §3.5), behind a switch in Advanced until P12's
/// core is done (Doc 42). It has two views: Joined, the posts of the
/// communities she subscribes to, with the row that opens her
/// subscriptions (Doc 46, R1), and Discover, which holds only the emerging
/// groups: people the node sees resharing each other's
/// posts under an `@-` tag. Each is a local observation. Nobody is a member
/// of it and answering sends nothing.
class FrontPageTab extends StatefulWidget {
  const FrontPageTab({super.key, required this.node, required this.open});

  final HomeNode node;
  final void Function(Widget) open;

  @override
  State<FrontPageTab> createState() => _FrontPageTabState();
}

/// "3 people", "1 day".
String counted(int n, String one, String many) => '$n ${n == 1 ? one : many}';

/// The names of `people`, joined.
String namesOf(List<FoundPerson> people) =>
    people.map((p) => p.name).join(', ');

class _FrontPageTabState extends State<FrontPageTab> {
  /// Joined, or Discover.
  bool _joined = true;
  final _groups = <DiscoverGroup>[];

  /// Answers given here since the page was read, by handle: Interested,
  /// or none for one taken back.
  final _answers = <BigInt, GroupChoice?>{};
  int _next = 0;
  bool _more = false;
  bool _loading = false;
  String? _error;
  bool _read = false;

  @override
  void initState() {
    super.initState();
    _load(fresh: true);
  }

  /// Reads the first page again, or the next one. A group already shown
  /// isn't added twice if the order moved between pages.
  Future<void> _load({required bool fresh}) async {
    if (_loading || widget.node.paired == null) return;
    setState(() => _loading = true);
    try {
      final page = await widget.node.app.emergingGroups(
        dismissed: false,
        page: fresh ? 0 : _next,
      );
      if (!mounted) return;
      setState(() {
        if (fresh) {
          _groups.clear();
          _answers.clear();
          _next = 0;
        }
        final held = _groups.map((g) => g.handle).toSet();
        _groups.addAll(page.groups.where((g) => !held.contains(g.handle)));
        for (final g in page.groups) {
          widget.node.readNow(g.posts);
        }
        _next += 1;
        _more = page.more;
        _error = null;
        _read = true;
      });
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _answer(DiscoverGroup g, GroupChoice? answer) async {
    final messenger = ScaffoldMessenger.of(context);
    try {
      await widget.node.app.answerGroup(handle: g.handle, answer: answer);
    } catch (e) {
      messenger.showSnackBar(SnackBar(content: Text(describeError(e))));
      return;
    }
    if (!mounted) return;
    final hidden = answer == GroupChoice.later || answer == GroupChoice.no;
    final at = _groups.indexOf(g);
    setState(() {
      if (hidden) {
        _groups.remove(g);
      } else {
        _answers[g.handle] = answer;
      }
    });
    if (!hidden) return;
    messenger.showSnackBar(
      SnackBar(
        content: Text(
          answer == GroupChoice.later
              ? 'Hidden for a week'
              : 'Hidden. Find it under groups you said No to.',
        ),
        action: SnackBarAction(
          label: 'Undo',
          onPressed: () async {
            await widget.node.app.answerGroup(handle: g.handle, answer: null);
            if (mounted && !_groups.contains(g)) {
              setState(() => _groups.insert(at.clamp(0, _groups.length), g));
            }
          },
        ),
      ),
    );
  }

  /// Her subscriptions, opened whatever Discover's state: they're read
  /// apart from it.
  Widget _subscriptions() => ListTile(
    contentPadding: EdgeInsets.zero,
    leading: const Icon(Icons.groups_outlined),
    title: const Text('Subscriptions'),
    subtitle: const Text('The communities your node works for'),
    trailing: const Icon(Icons.chevron_right),
    onTap: () => widget.open(
      SubscriptionsScreen(
        communities: widget.node.communities,
        // In place of the sheet: that's read once she wants to subscribe.
        onLook: (context, code) => Navigator.of(context).pushReplacement(
          MaterialPageRoute<void>(
            settings: lookingRoute,
            builder: (_) => CommunityLookScreen(node: widget.node, code: code),
          ),
        ),
      ),
    ),
  );

  /// The switch between the two views, and under Joined her subscriptions
  /// and what's asked of her there.
  Widget _header() => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      SegmentedButton<bool>(
        segments: const [
          ButtonSegment(
            value: true,
            label: Text('Joined'),
            icon: Icon(Icons.forum_outlined),
          ),
          ButtonSegment(
            value: false,
            label: Text('Discover'),
            icon: Icon(Icons.explore_outlined),
          ),
        ],
        selected: {_joined},
        onSelectionChanged: (to) => setState(() => _joined = to.single),
      ),
      if (_joined) _subscriptions(),
      if (_joined) SponsorRequestsRow(node: widget.node, open: widget.open),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final node = widget.node;
    final text = Theme.of(context).textTheme;
    final Widget body;
    if (node.paired == null) {
      body = const EmptyState(
        icon: Icons.explore_outlined,
        message: 'Pair this phone with your node to see what it discovers.',
      );
    } else if (_joined) {
      body = CommunityPostList(node: node, header: _header());
    } else if (!_read && _error != null) {
      body = ListView(
        padding: const EdgeInsets.all(Space.m),
        children: [
          _header(),
          EmptyState(
            icon: Icons.cloud_off,
            message: "Couldn't ask your node: $_error",
            action: FilledButton(
              onPressed: () => _load(fresh: true),
              child: const Text('Try again'),
            ),
          ),
        ],
      );
    } else if (!_read) {
      body = ListView(
        padding: const EdgeInsets.all(Space.m),
        children: [
          _header(),
          const Padding(
            padding: EdgeInsets.all(Space.l),
            child: Center(child: CircularProgressIndicator()),
          ),
        ],
      );
    } else {
      body = RefreshIndicator(
        onRefresh: () => _load(fresh: true),
        child: ListView(
          padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 96),
          children: [
            _header(),
            const SizedBox(height: Space.m),
            Text(
              'Groups your node noticed: people resharing each other\'s '
              'posts under the same @- tag. Seen from your node only, so '
              'the numbers are what it holds, not totals. Nobody here is '
              'a member of anything, and answering tells nobody.',
              style: text.bodyMedium,
            ),
            const SizedBox(height: Space.m),
            if (_groups.isEmpty)
              const EmptyState(
                icon: Icons.explore_outlined,
                message:
                    'No groups yet. When people keep resharing each '
                    "other's posts under an @- tag over a few days, your "
                    'node shows them here.',
              ),
            for (final g in _groups)
              _GroupCard(
                key: ValueKey(g.handle),
                group: g,
                answer: _answers.containsKey(g.handle)
                    ? _answers[g.handle]
                    : g.answer,
                onOpen: () => widget.open(GroupScreen(node: node, group: g)),
                onAnswer: (a) => _answer(g, a),
              ),
            if (_more)
              Padding(
                padding: const EdgeInsets.only(top: Space.s),
                child: Center(
                  child: OutlinedButton(
                    onPressed: _loading ? null : () => _load(fresh: false),
                    child: const Text('Show more'),
                  ),
                ),
              ),
            if (_error != null)
              Padding(
                padding: const EdgeInsets.only(top: Space.s),
                child: Text("Couldn't ask your node: $_error"),
              ),
            const SizedBox(height: Space.s),
            Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                onPressed: () => widget.open(
                  DismissedGroupsScreen(
                    node: node,
                    onTakenBack: () => _load(fresh: true),
                  ),
                ),
                child: const Text('Groups you said No to'),
              ),
            ),
          ],
        ),
      );
    }
    return body;
  }
}

class _GroupCard extends StatelessWidget {
  const _GroupCard({
    super.key,
    required this.group,
    required this.answer,
    required this.onOpen,
    required this.onAnswer,
  });

  final DiscoverGroup group;
  final GroupChoice? answer;
  final VoidCallback onOpen;
  final void Function(GroupChoice?) onAnswer;

  @override
  Widget build(BuildContext context) {
    final g = group;
    final text = Theme.of(context).textTheme;
    final interested = answer == GroupChoice.interested;
    return Card(
      margin: const EdgeInsets.only(bottom: Space.m),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onOpen,
        child: Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text('@-${g.tag}', style: text.titleMedium),
              const SizedBox(height: Space.xs),
              Text(
                'Seen from your node: ${counted(g.people, 'person', 'people')}, '
                'active on ${counted(g.days, 'day', 'days')} this month',
                style: text.bodySmall,
              ),
              if (g.founders.isNotEmpty) ...[
                const SizedBox(height: Space.s),
                Text('Could start it: ${namesOf(g.founders)}'),
              ],
              if (g.members.isNotEmpty)
                Text(
                  'Also: ${namesOf(g.members)}',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              if (g.posts.firstOrNull case final p?) ...[
                const SizedBox(height: Space.s),
                Text(
                  '${p.author}: ${p.text}',
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: text.bodySmall,
                ),
              ],
              const SizedBox(height: Space.s),
              Wrap(
                spacing: Space.s,
                runSpacing: Space.xs,
                children: [
                  interested
                      ? FilledButton.tonalIcon(
                          onPressed: () => onAnswer(null),
                          icon: const Icon(Icons.check),
                          label: const Text('Interested'),
                        )
                      : OutlinedButton(
                          onPressed: () => onAnswer(GroupChoice.interested),
                          child: const Text('Interested'),
                        ),
                  TextButton(
                    onPressed: () => onAnswer(GroupChoice.later),
                    child: const Text('Later'),
                  ),
                  TextButton(
                    onPressed: () => onAnswer(GroupChoice.no),
                    child: const Text('No'),
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// One emerging group: who's in it, as far as the node holds profiles,
/// and its newest posts under the tag.
class GroupScreen extends StatelessWidget {
  const GroupScreen({super.key, required this.node, required this.group});

  final HomeNode node;
  final DiscoverGroup group;

  @override
  Widget build(BuildContext context) {
    final g = group;
    final text = Theme.of(context).textTheme;
    Widget heading(String s) => Padding(
      padding: const EdgeInsets.fromLTRB(Space.m, Space.l, Space.m, Space.xs),
      child: Text(s, style: text.titleSmall),
    );
    return Scaffold(
      appBar: SkyBar(AppBar(title: Text('@-${g.tag}'))),
      body: ListView(
        padding: const EdgeInsets.only(bottom: Space.l),
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.m, Space.m, Space.m, 0),
            child: Text(
              'Seen from your node: ${counted(g.people, 'person', 'people')}, '
              'active on ${counted(g.days, 'day', 'days')} this month. It '
              "isn't a community yet: nobody is a member, and nobody runs it.",
            ),
          ),
          if (g.founders.isNotEmpty) ...[
            heading('Could start it'),
            for (final p in g.founders)
              PersonTile(key: ValueKey(p.identity), node: node, person: p),
          ],
          if (g.members.isNotEmpty) ...[
            heading('Also in it'),
            for (final p in g.members)
              PersonTile(key: ValueKey(p.identity), node: node, person: p),
          ],
          if (g.posts.isNotEmpty) ...[
            heading('Newest posts'),
            for (final p in g.posts)
              PostCard(key: ValueKey(p.id), node: node, post: p),
          ],
        ],
      ),
    );
  }
}

/// The groups answered No, so one can be taken back.
class DismissedGroupsScreen extends StatefulWidget {
  const DismissedGroupsScreen({
    super.key,
    required this.node,
    required this.onTakenBack,
  });

  final HomeNode node;
  final VoidCallback onTakenBack;

  @override
  State<DismissedGroupsScreen> createState() => _DismissedGroupsScreenState();
}

class _DismissedGroupsScreenState extends State<DismissedGroupsScreen> {
  final _groups = <DismissedGroup>[];
  int _next = 0;
  bool _more = false;
  bool _read = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final page = await widget.node.app.emergingGroups(
        dismissed: true,
        page: _next,
      );
      if (!mounted) return;
      setState(() {
        final held = _groups.map((g) => g.record).toSet();
        _groups.addAll(page.dismissed.where((g) => !held.contains(g.record)));
        _next += 1;
        _more = page.more;
        _read = true;
        _error = null;
      });
    } catch (e) {
      if (mounted) setState(() => _error = describeError(e));
    }
  }

  Future<void> _takeBack(DismissedGroup g) async {
    try {
      await widget.node.app.takeBackGroup(record: g.record);
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(describeError(e))));
      }
      return;
    }
    if (!mounted) return;
    setState(() => _groups.remove(g));
    widget.onTakenBack();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: SkyBar(AppBar(title: const Text('Groups you said No to'))),
      body: !_read
          ? (_error == null
                ? const Center(child: CircularProgressIndicator())
                : EmptyState(
                    icon: Icons.cloud_off,
                    message: "Couldn't ask your node: $_error",
                  ))
          : _groups.isEmpty
          ? const EmptyState(
              icon: Icons.explore_outlined,
              message: "You haven't said No to any group.",
            )
          : ListView(
              children: [
                for (final g in _groups)
                  ListTile(
                    key: ValueKey(g.record),
                    title: Text('@-${g.tag}'),
                    subtitle: Text(
                      [
                        counted(g.people, 'person', 'people'),
                        if (g.members.isNotEmpty) namesOf(g.members),
                        if (DateTime.tryParse(g.at) case final at?)
                          'said No ${formatAgo(at)}',
                      ].join(' · '),
                    ),
                    trailing: TextButton(
                      onPressed: () => _takeBack(g),
                      child: const Text('Take back'),
                    ),
                  ),
                if (_more)
                  Center(
                    child: OutlinedButton(
                      onPressed: _load,
                      child: const Text('Show more'),
                    ),
                  ),
              ],
            ),
    );
  }
}
