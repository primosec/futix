ALTER TABLE clubs DROP CONSTRAINT fk_clubs_coach;
ALTER TABLE clubs ADD CONSTRAINT fk_clubs_coach
    FOREIGN KEY (league_id, coach_id) REFERENCES league_members (league_id, user_id)
    ON DELETE SET NULL (coach_id);

ALTER TABLE players DROP CONSTRAINT fk_players_club;
ALTER TABLE players ADD CONSTRAINT fk_players_club
    FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE season_clubs DROP CONSTRAINT fk_season_clubs_club;
ALTER TABLE season_clubs ADD CONSTRAINT fk_season_clubs_club
    FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE matches DROP CONSTRAINT fk_matches_home;
ALTER TABLE matches ADD CONSTRAINT fk_matches_home
    FOREIGN KEY (season_id, division, home_club_id) REFERENCES season_clubs (season_id, division, club_id)
    ON DELETE CASCADE;

ALTER TABLE matches DROP CONSTRAINT fk_matches_away;
ALTER TABLE matches ADD CONSTRAINT fk_matches_away
    FOREIGN KEY (season_id, division, away_club_id) REFERENCES season_clubs (season_id, division, club_id)
    ON DELETE CASCADE;

ALTER TABLE match_lineups DROP CONSTRAINT fk_match_lineups_club;
ALTER TABLE match_lineups ADD CONSTRAINT fk_match_lineups_club
    FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE auction_lots DROP CONSTRAINT fk_auction_lots_leader;
ALTER TABLE auction_lots ADD CONSTRAINT fk_auction_lots_leader
    FOREIGN KEY (league_id, leader_club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE auction_lots DROP CONSTRAINT fk_auction_lots_seller;
ALTER TABLE auction_lots ADD CONSTRAINT fk_auction_lots_seller
    FOREIGN KEY (league_id, seller_club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE auction_bids DROP CONSTRAINT fk_auction_bids_club;
ALTER TABLE auction_bids ADD CONSTRAINT fk_auction_bids_club
    FOREIGN KEY (league_id, club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE transfer_offers DROP CONSTRAINT fk_transfer_offers_buyer;
ALTER TABLE transfer_offers ADD CONSTRAINT fk_transfer_offers_buyer
    FOREIGN KEY (league_id, buyer_club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;

ALTER TABLE transfer_offers DROP CONSTRAINT fk_transfer_offers_seller;
ALTER TABLE transfer_offers ADD CONSTRAINT fk_transfer_offers_seller
    FOREIGN KEY (league_id, seller_club_id) REFERENCES clubs (league_id, id) ON DELETE CASCADE;
