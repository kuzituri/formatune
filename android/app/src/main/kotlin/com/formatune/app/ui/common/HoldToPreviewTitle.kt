package com.formatune.app.ui.common

import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.indication
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.changedToUpIgnoreConsumed
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties

private class AboveAnchorPositionProvider(
    private val gapPx: Int,
    private val screenPaddingPx: Int,
    private val topSafePx: Int,
) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ): IntOffset {
        val preferredX = anchorBounds.left + (anchorBounds.width - popupContentSize.width) / 2
        val maxX = (windowSize.width - popupContentSize.width - screenPaddingPx).coerceAtLeast(screenPaddingPx)
        val x = preferredX.coerceIn(screenPaddingPx, maxX)

        val aboveY = anchorBounds.top - popupContentSize.height - gapPx
        val belowY = anchorBounds.bottom + gapPx
        val maxY = (windowSize.height - popupContentSize.height - screenPaddingPx).coerceAtLeast(topSafePx)
        val y = if (aboveY >= topSafePx) {
            aboveY
        } else if (belowY <= maxY) {
            belowY
        } else {
            topSafePx
        }
        return IntOffset(x, y)
    }
}

/**
 * Wraps [content] with normal tap handling ([onClick]) plus press-and-hold preview:
 * while the finger stays pressed past the long-press timeout, a high-contrast popup
 * appears directly above this element showing the untruncated [title] (and optional
 * [formatBadge] / [subtitle]), disappearing immediately upon release or scroll.
 */
@Composable
fun HoldToPreviewTitleBox(
    title: String,
    modifier: Modifier = Modifier,
    subtitle: String? = null,
    formatBadge: String? = null,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val haptics = LocalHapticFeedback.current
    val density = LocalDensity.current
    val interactionSource = remember { MutableInteractionSource() }
    var isHolding by remember { mutableStateOf(false) }

    DisposableEffect(Unit) {
        onDispose { isHolding = false }
    }

    val gapPx = with(density) { 8.dp.roundToPx() }
    val screenPaddingPx = with(density) { 12.dp.roundToPx() }
    val topSafePx = with(density) { 36.dp.roundToPx() }
    val positionProvider = remember(gapPx, screenPaddingPx, topSafePx) {
        AboveAnchorPositionProvider(
            gapPx = gapPx,
            screenPaddingPx = screenPaddingPx,
            topSafePx = topSafePx,
        )
    }

    Box(
        modifier = modifier
            .then(
                if (onClick != null) {
                    Modifier.indication(interactionSource, LocalIndication.current)
                } else {
                    Modifier
                }
            )
            .pointerInput(onClick, title) {
                awaitPointerEventScope {
                    while (true) {
                        val down = awaitFirstDown(requireUnconsumed = true)
                        val press = PressInteraction.Press(down.position)
                        interactionSource.tryEmit(press)
                        val timeout = viewConfiguration.longPressTimeoutMillis
                        val slop = viewConfiguration.touchSlop
                        var outcome = 0 // 1 = tap, 2 = canceled
                        try {
                            withTimeout(timeout) {
                                while (true) {
                                    val event = awaitPointerEvent(PointerEventPass.Main)
                                    val change = event.changes.firstOrNull { it.id == down.id }
                                    if (change == null) {
                                        outcome = 2
                                        break
                                    }
                                    if (change.isConsumed || (change.position - down.position).getDistance() > slop) {
                                        outcome = 2
                                        break
                                    }
                                    if (change.changedToUp()) {
                                        if (onClick != null) {
                                            change.consume()
                                        }
                                        outcome = 1
                                        break
                                    }
                                    if (!change.pressed) {
                                        outcome = 2
                                        break
                                    }
                                }
                            }
                        } catch (_: PointerEventTimeoutCancellationException) {
                            outcome = 2
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            isHolding = true
                            try {
                                while (true) {
                                    val event = awaitPointerEvent(PointerEventPass.Main)
                                    event.changes.forEach { change ->
                                        if (change.pressed || change.changedToUpIgnoreConsumed()) {
                                            change.consume()
                                        }
                                    }
                                    if (event.changes.all { !it.pressed }) {
                                        break
                                    }
                                }
                            } finally {
                                isHolding = false
                            }
                        }
                        if (outcome == 1) {
                            interactionSource.tryEmit(PressInteraction.Release(press))
                            onClick?.invoke()
                        } else {
                            interactionSource.tryEmit(PressInteraction.Cancel(press))
                        }
                    }
                }
            },
    ) {
        content()

        if (isHolding && title.isNotBlank()) {
            Popup(
                popupPositionProvider = positionProvider,
                properties = PopupProperties(focusable = false),
            ) {
                ElevatedCard(
                    shape = RoundedCornerShape(14.dp),
                    elevation = CardDefaults.elevatedCardElevation(defaultElevation = 10.dp),
                    colors = CardDefaults.elevatedCardColors(
                        containerColor = MaterialTheme.colorScheme.inverseSurface,
                        contentColor = MaterialTheme.colorScheme.inverseOnSurface,
                    ),
                    modifier = Modifier
                        .widthIn(min = 160.dp, max = 360.dp)
                        .padding(horizontal = 4.dp),
                ) {
                    Row(
                        modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                        verticalAlignment = Alignment.Top,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (!formatBadge.isNullOrBlank()) {
                            Surface(
                                color = MaterialTheme.colorScheme.primary,
                                shape = RoundedCornerShape(6.dp),
                                modifier = Modifier.padding(top = 2.dp),
                            ) {
                                Text(
                                    text = formatBadge.take(5),
                                    style = MaterialTheme.typography.labelSmall,
                                    fontWeight = FontWeight.Bold,
                                    color = MaterialTheme.colorScheme.onPrimary,
                                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 3.dp),
                                )
                            }
                        }
                        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = title,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                            )
                            if (!subtitle.isNullOrBlank() && subtitle != title) {
                                Text(
                                    text = subtitle,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.inverseOnSurface.copy(alpha = 0.78f),
                                    maxLines = 3,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}
