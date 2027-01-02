import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:osp_app/node.dart';
import 'package:osp_app/screens/community_screen.dart';
import 'package:osp_app/screens/community_thread_screen.dart';
import 'package:osp_app/screens/profile_screen.dart';
import 'package:osp_app/src/rust/api/osp.dart';
import 'package:osp_app/uploads.dart';

import 'community_fixture.dart';
import 'plain_words.dart';
import 'profile_test.dart' show profileOf, withFollowed;

/// Her node, as far as the people in a community go.
class _People extends FakeApp {
  final did = <String>[];

  /// Set, it refuses what she asks with this.
  String? refuse;
  Profile bob = profileOf('Bob', summary: 'Grows beans', fromCommunity: true);
  bool tells = true;

  Future<void> _take(String what) async {
    if (refuse case final why?) throw Exception(why);
    did.add(what);
  }

  @override
  Future<void> communityFollow({
    required String id,
    required String identity,
  }) async {
    await _take('follow $identity in $id');
    bob = withFollowed(bob);
  }

  @override
  Future<void> communitySuggestWriter({
    required String id,
    required String identity,
  }) => _take('suggest $identity in $id');

  @override
  Future<Profile> communityProfile({
    required String id,
    required String identity,
  }) async {
    did.add('profile of $identity in $id');
    return bob;
  }

  @override
  Future<ProfilePage> profileItems({
    required String identity,
    required String kind,
    String? before,
    required int limit,
  }) async => const ProfilePage(posts: []);

  @override
  Future<void> communityTellReplies({
    required String id,
    required bool on_,
  }) async {
    await _take('tell $on_ in $id');
    tells = on_;
  }

  @override
  Future<CommunityAboutView> communityAbout({required String id}) async =>
      CommunityAboutView(
        founders: const [],
        rules: '',
        noLongerFits: false,
        profile: CommunityShowsProfile.notAsked,
        tellsReplies: tells,
      );
}

CommunitySub _subscribed(CommunityMembershipState membership) => CommunitySub(
  id: 'gardeners',
  name: 'Gardeners',
  state: CommunityState.active,
  sinceMs: start,
  heldBytes: 0,
  files: 0,
  recordsBytes: 0,
  shareBytes: 1 << 30,
  conditions: const [],
  recognizedMember: true,
  contacts: const [],
  membership: membership,
);

void main() {
  late Directory root;
  late _People app;
  late HomeNode node;

  setUp(() {
    root = Directory.systemTemp.createTempSync('community_people_test');
    app = _People();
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

  Future<void> show(WidgetTester tester, Widget screen) async {
    phoneSized(tester);
    await tester.pumpWidget(MaterialApp(home: screen));
    await tester.pumpAndSettle();
  }

  /// A thread of Alice's, whom she can do nothing about, with a reply of
  /// Bob's.
  Future<void> thread(
    WidgetTester tester, {
    bool profile = true,
    bool follow = true,
    bool suggest = true,
  }) async {
    app.replies = (_, _) =>
        view([said('b', profile: profile, follow: follow, suggest: suggest)]);
    await show(
      tester,
      CommunityThreadScreen(
        node: node,
        community: 'gardeners',
        communityName: 'Gardeners',
        post: 'tomatoes',
        look: ThreadLook(),
      ),
    );
  }

  Future<List<String>> menu(WidgetTester tester, String who) async {
    await tester.tap(find.byTooltip('More about $who'));
    await tester.pumpAndSettle();
    return [
      for (final e in tester.widgetList<PopupMenuItem<String>>(
        find.byType(PopupMenuItem<String>),
      ))
        if (e.enabled) (e.child! as Text).data!,
    ];
  }

  testWidgets(
    'the menu on a name has what she can do about them, and no more',
    (tester) async {
      await thread(tester);
      expect(await menu(tester, 'Bob'), [
        'Share',
        'Profile',
        'Follow Bob',
        'Suggest as a Writer',
        'Block Bob',
        'Report',
      ]);
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();
      expect(await menu(tester, 'Alice'), ['Block Alice', 'Report']);
      await tester.tapAt(Offset.zero);
      await tester.pumpAndSettle();
      // She hasn't shown who she is, so there's no profile to open either.
      await tester.tap(find.text('Alice').first);
      await tester.pumpAndSettle();
      expect(find.byType(ProfileScreen), findsNothing);
    },
  );

  testWidgets('she follows somebody by what they show there', (tester) async {
    await thread(tester);
    await menu(tester, 'Bob');
    final asked = app.threadsAsked.length;
    await tester.tap(find.text('Follow Bob'));
    await tester.pumpAndSettle();
    expect(app.did, ['follow id-Bob in gardeners']);
    expect(
      find.text(
        'Following Bob. Their posts reach Home once their node answers.',
      ),
      findsOne,
    );
    expect(
      app.threadsAsked.length,
      greaterThan(asked),
      reason: 'the menu goes by what her node says now',
    );
    // It holds for what of his isn't read again either.
    expect(await menu(tester, 'Bob'), isNot(contains('Follow Bob')));
  });

  testWidgets("blocked from their profile, somebody's words are gone", (
    tester,
  ) async {
    await thread(tester);
    expect(find.text('reply b'), findsOne);
    await menu(tester, 'Bob');
    await tester.tap(find.text('Profile'));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('More'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Block'));
    await tester.pumpAndSettle();
    app.replies = (_, _) => view([]);
    await tester.tap(find.widgetWithText(FilledButton, 'Block'));
    await tester.pumpAndSettle();
    expect(find.byType(ProfileScreen), findsNothing);
    expect(find.text('reply b'), findsNothing);
    expect(find.text('Show new replies'), findsNothing);
  });

  testWidgets('suggesting somebody says first that it is signed and seen', (
    tester,
  ) async {
    await thread(tester);
    await menu(tester, 'Bob');
    await tester.tap(find.text('Suggest as a Writer'));
    await tester.pumpAndSettle();
    expect(find.text('Suggest Bob as a Writer?'), findsOne);
    expect(
      find.textContaining("signed with your ID, and others there can see it"),
      findsOne,
    );
    expect(find.textContaining('a moderator decides'), findsOne);
    expectPlainWords(tester);
    expect(app.did, isEmpty);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(app.did, isEmpty);

    // What her node says against it is what she reads.
    app.refuse = 'you have 10 suggestions open there';
    await menu(tester, 'Bob');
    await tester.tap(find.text('Suggest as a Writer'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Suggest'));
    await tester.pumpAndSettle();
    expect(find.textContaining('10 suggestions open there'), findsOne);

    app.refuse = null;
    await menu(tester, 'Bob');
    await tester.tap(find.text('Suggest as a Writer'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Suggest'));
    await tester.pumpAndSettle();
    expect(app.did, ['suggest id-Bob in gardeners']);
    expect(await menu(tester, 'Bob'), isNot(contains('Suggest as a Writer')));
  });

  testWidgets("a profile opens as it's shown there, and is followed by that", (
    tester,
  ) async {
    await thread(tester);
    await menu(tester, 'Bob');
    await tester.tap(find.text('Profile'));
    await tester.pumpAndSettle();
    expect(find.text('Grows beans'), findsOne);
    // Her node has no link to somebody it knows only from a community.
    expect(find.byTooltip('Share this profile'), findsNothing);
    expect(find.text('How are we connected?'), findsNothing);
    // What he posted there is there, and nothing else of his is here.
    expect(find.textContaining('only from the community'), findsOne);
    expect(find.textContaining('Posts 0'), findsNothing);
    expect(find.text('No posts here yet.'), findsNothing);
    await tester.tap(find.widgetWithText(FilledButton, 'Follow'));
    await tester.pumpAndSettle();
    expect(app.did, [
      'profile of id-Bob in gardeners',
      'follow id-Bob in gardeners',
      'profile of id-Bob in gardeners',
    ]);
    expect(find.text('Following'), findsOne);
  });

  testWidgets('a community says where she stands, and whether she is told of '
      'replies', (tester) async {
    app.subs = [
      _subscribed(
        const CommunityMembershipState(
          standing: CommunityStanding.member,
          role: CommunityRole.reader,
          vouching: true,
          offers: [
            CommunityWriterOffer(
              recognition: 'r',
              moderator: 'id-Alice',
              openUntilMs: 1798113600000,
              moderatorName: 'Alice',
            ),
          ],
        ),
      ),
    ];
    await show(
      tester,
      CommunityScreen(node: node, id: 'gardeners', name: 'Gardeners'),
    );
    expect(find.text("You're a Reader"), findsOne);
    await tester.tap(find.text('About'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('An offer to be a Writer is waiting for you'),
      findsOne,
    );
    expectPlainWords(tester);

    final tell = find.widgetWithText(
      SwitchListTile,
      'Tell me about replies to me here',
    );
    expect(tester.widget<SwitchListTile>(tell).value, isTrue);
    // No phone but an Android one has the notification.
    expect(find.text('Reactions too, in Activity'), findsOne);
    await tester.tap(tell);
    await tester.pumpAndSettle();
    expect(app.did, ['tell false in gardeners']);
    expect(tester.widget<SwitchListTile>(tell).value, isFalse);

    // It stays as it is when her node doesn't take it.
    app.refuse = 'no contact';
    await tester.tap(tell);
    await tester.pumpAndSettle();
    expect(tester.widget<SwitchListTile>(tell).value, isFalse);
    expect(find.textContaining("Couldn't reach your node"), findsOne);
  });
}
