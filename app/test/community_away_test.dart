import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/community_words.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/community_thread_screen.dart';
import 'package:osp_app/screens/front_page_tab.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

import 'community_fixture.dart';
import 'plain_words.dart';

/// What she read last, while her node can't be reached (Doc 46, R9).
void main() {
  late Directory root;
  late FakeApp app;
  late HomeNode node;
  final then = DateTime.now().subtract(const Duration(days: 2));

  setUp(() {
    root = Directory.systemTemp.createTempSync('community_away_test');
    app = FakeApp();
    node =
        HomeNode.forTests(
            app,
            UploadsFolder(
              Directory('${root.path}/uploads'),
              pickerDir: Directory('${root.path}/cache'),
            ),
          )
          ..paired = const NodeInfo(name: 'Kim', identity: 'id-Kim', paired: '')
          ..reachability = Reachability.offline;
  });
  tearDown(() {
    node.dispose();
    root.deleteSync(recursive: true);
  });

  void away() {
    app
      ..posts = ((_, _, _) => throw Exception('no contact'))
      ..replies = ((_, _) => throw Exception('no contact'));
  }

  Future<void> show(WidgetTester tester, Widget screen) async {
    phoneSized(tester);
    await tester.pumpWidget(MaterialApp(home: screen));
    await tester.pumpAndSettle();
  }

  Future<void> joined(WidgetTester tester) => show(
    tester,
    Scaffold(
      body: FrontPageTab(node: node, open: (_) {}),
    ),
  );

  Future<void> thread(WidgetTester tester, {String? under}) => show(
    tester,
    CommunityThreadScreen(
      node: node,
      community: 'gardeners',
      communityName: 'Gardeners',
      post: 'tomatoes',
      under: under,
      look: ThreadLook(),
    ),
  );

  SavedCommunityPosts page(List<CommunityPostItem> posts) =>
      SavedCommunityPosts(
        page: CommunityPostsPage(
          posts: posts,
          next: const CommunityPostPlace(ms: 1, community: 'c', post: 'p'),
        ),
        readMs: then.millisecondsSinceEpoch,
      );

  final line = readBeforeWords(then, away: true);

  testWidgets('Joined shows what was there, and when', (tester) async {
    away();
    app.keptPosts = page([posted('a', text: 'First')]);
    await joined(tester);
    expect(find.text('First'), findsOneWidget);
    expect(find.text(line), findsOneWidget);
    expect(line, contains(' on 20'), reason: 'not today');
    expect(find.textContaining("Couldn't ask"), findsNothing);
    expect(find.text('More posts'), findsNothing);
    expectPlainWords(tester);

    // It goes on trying, and what's new takes its place by itself.
    app.posts = (_, _, _) =>
        CommunityPostsPage(posts: [posted('b', text: 'Second')]);
    node.reachability = Reachability.online;
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(find.text('Second'), findsOneWidget);
    expect(find.text('First'), findsNothing);
    expect(find.text(line), findsNothing);
  });

  testWidgets('with nothing kept she is told what failed', (tester) async {
    away();
    await joined(tester);
    expect(find.textContaining("Couldn't ask your node"), findsOneWidget);
  });

  testWidgets('a node that answers, if only with a refusal, is not away', (
    tester,
  ) async {
    away();
    app.keptPosts = page([posted('a', text: 'First')]);
    node.reachability = Reachability.online;
    await joined(tester);
    expect(find.text('First'), findsNothing);
    expect(find.textContaining("Couldn't ask your node"), findsOneWidget);
  });

  testWidgets('what she has on the screen is not replaced by something older', (
    tester,
  ) async {
    node.reachability = Reachability.online;
    app
      ..posts = ((_, _, _) =>
          CommunityPostsPage(posts: [posted('b', text: 'Second')]))
      ..keptPosts = page([posted('a', text: 'First')]);
    await joined(tester);
    away();
    node.reachability = Reachability.offline;
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(find.text('Second'), findsOneWidget);
    expect(find.text('First'), findsNothing);
  });

  testWidgets("a community's own page has nothing kept", (tester) async {
    away();
    app.keptPosts = page([posted('a', text: 'First')]);
    await show(
      tester,
      CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
    );
    expect(find.text('First'), findsNothing);
    expect(find.textContaining("Couldn't ask your node"), findsOneWidget);
  });

  testWidgets('a thread can be read and not written in', (tester) async {
    away();
    app.keptThreads['tomatoes'] = SavedCommunityThread(
      view: view([
        said('a', text: 'Mine are still green'),
      ], next: const CommunityReplyPlace(ms: 1, reply: 'a')),
      readMs: then.millisecondsSinceEpoch,
    );
    await thread(tester);
    expect(find.text('Mine are still green'), findsOneWidget);
    expect(find.text(line), findsOneWidget);
    expect(
      find.textContaining("Your node can't be reached now. What you"),
      findsOneWidget,
    );
    expect(
      tester
          .widget<OutlinedButton>(
            find.widgetWithText(OutlinedButton, 'More replies'),
          )
          .onPressed,
      null,
    );
    expectPlainWords(tester);

    app.replies = (_, _) => view([said('b', text: 'Mine are red')]);
    node.reachability = Reachability.online;
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(find.text('Mine are red'), findsOneWidget);
    expect(find.text('Mine are still green'), findsNothing);
    expect(find.text(line), findsNothing);
  });

  testWidgets('reading what was kept is no new look at the thread', (
    tester,
  ) async {
    away();
    app.keptThreads['tomatoes'] = SavedCommunityThread(
      view: view([said('a')]),
      readMs: then.millisecondsSinceEpoch,
    );
    app.keptPosts = page([posted('tomatoes', text: 'First')]);
    await joined(tester);
    await tester.tap(find.text('First'));
    await tester.pumpAndSettle();
    expect(find.text('reply a'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(app.looked, isEmpty);
  });

  testWidgets("a page about one reply isn't among what's kept", (tester) async {
    away();
    app.keptThreads['tomatoes'] = SavedCommunityThread(
      view: view([said('a')]),
      readMs: then.millisecondsSinceEpoch,
    );
    await thread(tester, under: 'a');
    expect(find.text('reply a'), findsNothing);
    expect(find.textContaining("Couldn't ask your node"), findsOneWidget);
  });
}
