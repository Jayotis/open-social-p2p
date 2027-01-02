import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/advanced_screen.dart';
import 'package:osp_app/screens/front_page_tab.dart';
import 'package:osp_app/shell.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

import 'plain_words.dart';
import 'shell_test.dart' show nodeStatus;

/// The node, as far as Discover goes (ADR 0046 §3.5).
class FakeApp implements OspApp {
  /// Its pages of groups, and of groups answered No.
  List<DiscoverPage> pages = [];
  List<DiscoverPage> dismissedPages = [];
  final asked = <(bool, int)>[];
  final answered = <(BigInt, GroupChoice?)>[];
  final takenBack = <BigInt>[];

  @override
  Future<DiscoverPage> emergingGroups({
    required bool dismissed,
    required int page,
  }) async {
    asked.add((dismissed, page));
    final from = dismissed ? dismissedPages : pages;
    return page < from.length
        ? from[page]
        : const DiscoverPage(groups: [], dismissed: [], more: false);
  }

  /// Joined, the tab's other view, has nothing in it here.
  @override
  Future<CommunityPostsPage> communityPosts({
    String? id,
    required bool newest,
    CommunityPostPlace? after,
    required int limit,
  }) async => const CommunityPostsPage(posts: []);

  @override
  Future<void> answerGroup({
    required BigInt handle,
    GroupChoice? answer,
  }) async => answered.add((handle, answer));

  @override
  Future<void> takeBackGroup({required BigInt record}) async =>
      takenBack.add(record);

  @override
  Future<NodeStatus> status() async => nodeStatus();

  @override
  Future<List<Post>> feed({required int limit}) async => [];

  @override
  Future<HideListState> hideList() async => const HideListState(
    inUse: true,
    hasKey: true,
    checked: true,
    exceptions: [],
  );

  @override
  String deviceId() => 'device-0123456789';

  @override
  String recentLog({required int lines}) => '';

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw UnimplementedError('${invocation.memberName}');
}

FoundPerson person(String name, {bool followed = false}) => FoundPerson(
  identity: 'id-$name',
  name: name,
  followed: followed,
  regions: const [],
);

Post post(String author, String text) => Post(
  regions: const [],
  id: 'post-$author-$text',
  author: author,
  authorIdentity: 'id-$author',
  published: '2026-12-01T00:00:00Z',
  text: text,
  media: const [],
  resharerHosts: false,
  liked: false,
  opened: true,
);

DiscoverGroup group(
  int handle,
  String tag, {
  int people = 3,
  int days = 3,
  GroupChoice? answer,
}) => DiscoverGroup(
  handle: BigInt.from(handle),
  tag: tag,
  people: people,
  founders: [person('Alice', followed: true), person('Jimmy')],
  members: [person('Kim')],
  posts: [post('Alice', 'Panning at the creek @-$tag')],
  days: days,
  answer: answer,
);

DiscoverPage page(List<DiscoverGroup> groups, {bool more = false}) =>
    DiscoverPage(groups: groups, dismissed: const [], more: more);

void main() {
  late Directory root;
  late FakeApp app;
  late HomeNode node;

  setUp(() {
    root = Directory.systemTemp.createTempSync('discover_test');
    app = FakeApp();
    node = HomeNode.forTests(
      app,
      UploadsFolder(
        Directory('${root.path}/uploads'),
        pickerDir: Directory('${root.path}/cache'),
      ),
    );
    node.paired = const NodeInfo(
      name: 'Kim',
      identity: 'id-Kim',
      paired: '2026-11-14T00:00:00Z',
    );
    node.reachability = Reachability.online;
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  Future<void> showTab(WidgetTester tester) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: FrontPageTab(
            node: node,
            open: (screen) => Navigator.of(
              tester.element(find.byType(FrontPageTab)),
            ).push(MaterialPageRoute(builder: (_) => screen)),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Discover'));
    await tester.pumpAndSettle();
  }

  testWidgets('the Front Page is a tab only with its switch in Advanced on', (
    tester,
  ) async {
    Future<void> shell() async {
      await tester.pumpWidget(
        MaterialApp(
          home: ListenableBuilder(
            listenable: node,
            builder: (_, _) => AppShell(node: node),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    await shell();
    expect(
      find.widgetWithText(NavigationDestination, 'Front Page'),
      findsNothing,
    );
    expect(app.asked, isEmpty, reason: 'nothing asked while it is off');

    await tester.pumpWidget(MaterialApp(home: AdvancedScreen(node: node)));
    await tester.pumpAndSettle();
    final frontPage = find.widgetWithText(
      SwitchListTile,
      'Show the Front Page',
    );
    await tester.scrollUntilVisible(
      frontPage,
      100,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.ensureVisible(frontPage);
    await tester.pumpAndSettle();
    await tester.tap(
      find.descendant(of: frontPage, matching: find.byType(Switch)),
    );
    await tester.pumpAndSettle();
    expect(node.frontPage, isTrue);

    await shell();
    await tester.tap(find.widgetWithText(NavigationDestination, 'Front Page'));
    await tester.pumpAndSettle();
    expect(find.text('Discover'), findsOne);
    expect(app.asked, [(false, 0)]);
    expectPlainWords(tester);

    // Turned off while open, it goes back to Home.
    node.setFrontPage(false);
    await tester.pumpAndSettle();
    expect(
      find.widgetWithText(NavigationDestination, 'Front Page'),
      findsNothing,
    );
    expect(
      find.descendant(of: find.byType(AppBar), matching: find.text('Home')),
      findsOne,
    );
  });

  testWidgets('each group says it is seen from your node', (tester) async {
    app.pages = [
      page([group(1, 'Gold', people: 12, days: 5), group(2, 'Opal')]),
    ];
    await showTab(tester);
    expect(find.text('@-Gold'), findsOne);
    expect(find.text('@-Opal'), findsOne);
    expect(
      find.text('Seen from your node: 12 people, active on 5 days this month'),
      findsOne,
    );
    expect(find.text('Could start it: Alice, Jimmy'), findsNWidgets(2));
    expect(find.text('Also: Kim'), findsNWidgets(2));
    expect(find.textContaining('not totals'), findsOne);
    expect(find.textContaining('members of'), findsNothing);
    expectPlainWords(tester);

    // A group opens to its people and posts.
    await tester.tap(find.text('@-Gold'));
    await tester.pumpAndSettle();
    expect(find.byType(GroupScreen), findsOne);
    expect(find.textContaining("isn't a community yet"), findsOne);
    expect(find.text('Could start it'), findsOne);
    expect(find.text('Newest posts'), findsOne);
    expectPlainWords(tester);
  });

  testWidgets('Interested is marked; Later and No hide the group', (
    tester,
  ) async {
    app.pages = [
      page([group(1, 'Gold'), group(2, 'Opal'), group(3, 'Jade')]),
    ];
    await showTab(tester);

    final gold = find.ancestor(
      of: find.text('@-Gold'),
      matching: find.byType(Card),
    );
    await tester.tap(
      find.descendant(of: gold, matching: find.text('Interested')),
    );
    await tester.pumpAndSettle();
    expect(app.answered.last, (BigInt.one, GroupChoice.interested));
    expect(
      find.descendant(of: gold, matching: find.byIcon(Icons.check)),
      findsOne,
    );
    // Tapped again, Interested is taken back.
    await tester.tap(
      find.descendant(of: gold, matching: find.text('Interested')),
    );
    await tester.pumpAndSettle();
    expect(app.answered.last, (BigInt.one, null));

    final opal = find.ancestor(
      of: find.text('@-Opal'),
      matching: find.byType(Card),
    );
    // Below the Subscriptions row, it can start under the screen's edge.
    await tester.ensureVisible(
      find.descendant(of: opal, matching: find.text('Later')),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: opal, matching: find.text('Later')));
    await tester.pumpAndSettle();
    expect(app.answered.last, (BigInt.two, GroupChoice.later));
    expect(find.text('@-Opal'), findsNothing);
    expect(find.text('Hidden for a week'), findsOne);
    await tester.tap(find.text('Undo'));
    await tester.pumpAndSettle();
    expect(app.answered.last, (BigInt.two, null));
    expect(find.text('@-Opal'), findsOne);

    final jade = find.ancestor(
      of: find.text('@-Jade'),
      matching: find.byType(Card),
    );
    await tester.scrollUntilVisible(
      find.descendant(of: jade, matching: find.text('No')),
      100,
      scrollable: find.byType(Scrollable).first,
    );
    // Clear of the bottom edge, where the last notice was.
    await tester.drag(find.byType(Scrollable).first, const Offset(0, -300));
    await tester.pumpAndSettle();
    await tester.tap(find.descendant(of: jade, matching: find.text('No')));
    await tester.pumpAndSettle();
    expect(app.answered.last, (BigInt.from(3), GroupChoice.no));
    expect(find.text('@-Jade'), findsNothing);
  });

  testWidgets('Show more reads the next page, without repeats', (tester) async {
    app.pages = [
      page([group(1, 'Gold'), group(2, 'Opal')], more: true),
      // The order moved: Opal is on the next page too.
      page([group(2, 'Opal'), group(3, 'Jade')]),
    ];
    await showTab(tester);
    expect(find.text('@-Jade'), findsNothing);
    await tester.scrollUntilVisible(
      find.text('Show more'),
      100,
      scrollable: find.byType(Scrollable).first,
    );
    await tester.tap(find.text('Show more'));
    await tester.pumpAndSettle();
    expect(app.asked, [(false, 0), (false, 1)]);
    expect(find.text('@-Opal'), findsOne);
    await tester.scrollUntilVisible(
      find.text('@-Jade'),
      100,
      scrollable: find.byType(Scrollable).first,
    );
    expect(find.text('Show more'), findsNothing);
  });

  testWidgets('a No can be found and taken back', (tester) async {
    app.dismissedPages = [
      DiscoverPage(
        groups: const [],
        dismissed: [
          DismissedGroup(
            record: BigInt.from(7),
            tag: 'Gold',
            people: 4,
            members: [person('Alice')],
            at: '2026-12-01T00:00:00Z',
          ),
        ],
        more: false,
      ),
    ];
    await showTab(tester);
    expect(find.textContaining('No groups yet'), findsOne);
    await tester.tap(find.text('Groups you said No to'));
    await tester.pumpAndSettle();
    expect(find.text('@-Gold'), findsOne);
    expect(find.textContaining('4 people · Alice · said No'), findsOne);
    await tester.tap(find.text('Take back'));
    await tester.pumpAndSettle();
    expect(app.takenBack, [BigInt.from(7)]);
    expect(find.text("You haven't said No to any group."), findsOne);
    // Discover is read again for the group to come back.
    expect(app.asked.where((a) => a == (false, 0)).length, 2);
  });
}
