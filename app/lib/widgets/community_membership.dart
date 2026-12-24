/// Her membership on a community's page (P12 stage 5.7, ADR 0048 §5.7): an
/// offer that waits for her answer, where she stands, and what's hers to
/// set. Never a score, a count or how far along she is.
library;

import 'package:flutter/material.dart';

import '../community_membership.dart';
import '../theme.dart';

/// A moderator's offer to her to be a Writer, with what accepting does.
class WriterOfferCard extends StatelessWidget {
  const WriterOfferCard(
    this.offer, {
    super.key,
    required this.community,
    required this.membership,
    required this.paused,
    required this.now,
    required this.accept,
  });

  final WriterOffer offer;
  final String community;
  final CommunityMembership membership;

  /// The community is paused: her node signs nothing there.
  final bool paused;
  final DateTime now;

  /// Null while it can't be sent.
  final VoidCallback? accept;

  @override
  Widget build(BuildContext context) {
    const gap = SizedBox(height: Space.s);
    return Card(
      margin: const EdgeInsets.symmetric(
        horizontal: Space.m,
        vertical: Space.s,
      ),
      child: Padding(
        padding: const EdgeInsets.all(Space.m),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              offerWords(offer.moderatorName, community),
              style: Theme.of(context).textTheme.titleMedium,
            ),
            gap,
            const Text(writerWords),
            gap,
            Text(offerDoesWords(offer, membership, now: now)),
            gap,
            if (paused) const Text(offerPausedWords),
            FilledButton(
              onPressed: paused ? null : accept,
              child: const Text('Accept'),
            ),
          ],
        ),
      ),
    );
  }
}

/// Where she stands in a community, whether her node vouches for others
/// there, and what her role lets her do or give up.
class MembershipSection extends StatelessWidget {
  const MembershipSection(
    this.membership, {
    super.key,
    required this.community,
    required this.paused,
    required this.now,
    required this.can,
    required this.setVouching,
    required this.openSuggested,
    required this.stopWriting,
  });

  final CommunityMembership membership;
  final String community;

  /// The community is paused: her node does nothing for it.
  final bool paused;
  final DateTime now;

  /// Her node can be asked now.
  final bool can;
  final ValueChanged<bool> setVouching;
  final VoidCallback openSuggested;
  final VoidCallback stopWriting;

  @override
  Widget build(BuildContext context) {
    final m = membership;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.all(Space.m),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Membership',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              Text(
                membershipWords(
                  m,
                  community: community,
                  paused: paused,
                  now: now,
                ),
              ),
            ],
          ),
        ),
        SwitchListTile(
          title: const Text(vouchingTitle),
          subtitle: Text(vouchingWords(m)),
          value: m.vouching,
          onChanged: can ? setVouching : null,
        ),
        if (m.seesSuggested)
          ListTile(
            leading: const Icon(Icons.how_to_reg_outlined),
            title: const Text('Suggested Writers'),
            subtitle: const Text('Readers you might recognize as Writers'),
            trailing: const Icon(Icons.chevron_right),
            enabled: can && !paused,
            onTap: openSuggested,
          ),
        if (m.isWriter)
          ListTile(
            leading: const Icon(Icons.edit_off_outlined),
            title: const Text('Stop being a Writer'),
            enabled: can && !paused,
            onTap: stopWriting,
          ),
        ExpansionTile(
          // What comes and goes above it doesn't close it.
          key: const ValueKey('how membership works'),
          title: const Text('How membership works'),
          childrenPadding: const EdgeInsets.fromLTRB(
            Space.m,
            0,
            Space.m,
            Space.m,
          ),
          expandedCrossAxisAlignment: CrossAxisAlignment.start,
          children: [
            for (final (i, line) in membershipExplained.indexed)
              Padding(
                padding: EdgeInsets.only(top: i == 0 ? 0 : Space.s),
                child: Text(line),
              ),
          ],
        ),
      ],
    );
  }
}
