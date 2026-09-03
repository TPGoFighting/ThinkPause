import 'package:flutter/material.dart';

import '../domain/cloud_consent.dart';

/// Visible cloud-processing state and controls for a single writing page.
///
/// The parent owns the consent state so a user can withdraw it immediately.
class CloudSubmissionPanel extends StatelessWidget {
  const CloudSubmissionPanel({
    super.key,
    required this.consent,
    required this.onRequestConsent,
    required this.onRevokeConsent,
    required this.onSubmit,
  });

  final CloudConsent consent;
  final VoidCallback onRequestConsent;
  final VoidCallback onRevokeConsent;
  final VoidCallback? onSubmit;

  @override
  Widget build(BuildContext context) {
    final isAllowed = consent.allowsSubmission;
    final colorScheme = Theme.of(context).colorScheme;

    return SafeArea(
      top: false,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: isAllowed
                ? colorScheme.secondaryContainer
                : colorScheme.surfaceContainerHighest,
            borderRadius: BorderRadius.circular(12),
          ),
          child: Padding(
            padding: const EdgeInsets.all(12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    Icon(
                      isAllowed ? Icons.verified_user_outlined : Icons.lock_outline,
                      semanticLabel: isAllowed ? '本页云端同意已确认' : '本页云端同意未确认',
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        isAllowed
                            ? '已同意云端处理本页'
                            : '云端处理未启用：本页仅保留在设备上',
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Text(
                  isAllowed
                      ? '你可以随时撤回同意；撤回后将立即禁用云端提交。'
                      : '确认同意前，无法请求云端回复。',
                ),
                const SizedBox(height: 12),
                Wrap(
                  alignment: WrapAlignment.end,
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    OutlinedButton.icon(
                      onPressed: isAllowed ? onRevokeConsent : onRequestConsent,
                      icon: Icon(isAllowed ? Icons.undo : Icons.privacy_tip_outlined),
                      label: Text(isAllowed ? '撤回本页同意' : '查看隐私说明'),
                    ),
                    Tooltip(
                      message: isAllowed ? '当前版本不会上传内容。' : '请先确认同意云端处理本页。',
                      child: FilledButton.icon(
                        onPressed: isAllowed ? onSubmit : null,
                        icon: const Icon(Icons.auto_awesome_outlined),
                        label: const Text('请求云端回复'),
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
