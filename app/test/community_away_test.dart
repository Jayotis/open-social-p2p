import 'dart:async';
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
      ..aboutFails = true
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

  /// The node is there, or isn't, and every screen hears so.
  void nowIs(Reachability state) {
    node.reachability = state;
    // ignore: invalid_use_of_protected_member, invalid_use_of_visible_for_testing_member
    node.notifyListeners();
  }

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

  testWidgets('with nothing kept she is told so, before the question fails', (
    tester,
  ) async {
    final answer = app.silent = Completer();
    Future<void> opened(Widget screen) async {
      phoneSized(tester);
      await tester.pumpWidget(MaterialApp(home: screen));
      await tester.pump();
      await tester.pump();
      expect(find.text(notKeptWords), findsOneWidget);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expectPlainWords(tester);
    }

    await opened(
      Scaffold(
        body: FrontPageTab(node: node, open: (_) {}),
      ),
    );
    await opened(
      CommunityThreadScreen(
        node: node,
        community: 'gardeners',
        communityName: 'Gardeners',
        post: 'tomatoes',
        look: ThreadLook(),
      ),
    );
    // The node is back, and has been asked already.
    app.replies = (_, _) => view([said('b', text: 'Mine are red')]);
    node.reachability = Reachability.online;
    answer.complete();
    await tester.pumpAndSettle();
    expect(find.text('Mine are red'), findsOneWidget);
    expect(find.text(notKeptWords), findsNothing);
  });

  testWidgets('a node that answers is there again from that moment', (
    tester,
  ) async {
    node.reachability = Reachability.online;
    app.posts = (_, _, _) =>
        CommunityPostsPage(posts: [posted('a', text: 'First')]);
    await joined(tester);
    nowIs(Reachability.offline);
    await tester.pump();
    final when = find.textContaining('This is what was here at');
    expect(when, findsOneWidget);
    // Its status is asked for by nobody else here.
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(when, findsNothing);
    expect(node.reachability, Reachability.online);

    nowIs(Reachability.offline);
    app.replies = (_, _) => view([said('b', text: 'Mine are red')]);
    await thread(tester);
    expect(find.text('Mine are red'), findsOneWidget);
    expect(when, findsNothing);
    expect(node.reachability, Reachability.online);
  });

  testWidgets('a phone still on its way to the node waits', (tester) async {
    app.silent = Completer();
    node.reachability = Reachability.connecting;
    phoneSized(tester);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: FrontPageTab(node: node, open: (_) {}),
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
    expect(find.text(notKeptWords), findsNothing);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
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
    nowIs(Reachability.offline);
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(find.text('Second'), findsOneWidget);
    expect(find.text('First'), findsNothing);
    // It says since when it may be old, and only while the node is away.
    final when = find.textContaining('This is what was here at');
    expect(when, findsOneWidget);
    nowIs(Reachability.online);
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(when, findsNothing);
  });

  testWidgets('a thread on the screen as her node goes says when it was read', (
    tester,
  ) async {
    node.reachability = Reachability.online;
    app.replies = (_, _) => view([said('b', text: 'Mine are red')]);
    await thread(tester);
    final when = find.textContaining('This is what was here at');
    expect(when, findsNothing);
    away();
    nowIs(Reachability.offline);
    await tester.pump(const Duration(seconds: 16));
    await tester.pumpAndSettle();
    expect(find.text('Mine are red'), findsOneWidget);
    expect(when, findsOneWidget);
  });

  testWidgets("a community's own page has nothing kept", (tester) async {
    away();
    app.keptPosts = page([posted('a', text: 'First')]);
    await show(
      tester,
      CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
    );
    expect(find.text('First'), findsNothing);
    expect(find.text(notKeptWords), findsOneWidget);
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(find.text(notKeptWords), findsOneWidget);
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
    expect(find.text(notKeptWords), findsOneWidget);
  });
}
